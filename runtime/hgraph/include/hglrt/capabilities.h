// Core's capabilities (`hgl/native/capabilities.hgl`; core's CAP-1 to
// CAP-7, the language's TIME-8): the native types `Logger`, `Clock`,
// `Scheduler`, `Alarm`, `GlobalState` and `RunConfig`, and the native
// operations on them.
//
// CAP-1: "Each capability but `out` has a native type of core's module ...
// Core constructs none in HGL. A property is read as an ordinary value and is
// not assigned." Each type here is made from the hgraph view a node's hook
// is given for it, which the generated code declares as a parameter of the
// hook and makes the type from at the top of the hook, once:
//
//   | HGL         | made from                                       |
//   | ----------- | ----------------------------------------------- |
//   | Logger      | `hgraph::LoggerView`                            |
//   | Clock       | `hgraph::EvaluationClockView`                   |
//   | Scheduler   | `hgraph::NodeScheduler` and the hook (`Hook`)   |
//   | Alarm       | `hgraph::NodeScheduler` and the hook (`Hook`)   |
//   | GlobalState | `hgraph::GlobalStateView`, of a node's hook or  |
//   |             | of a graph's wiring, by `run_store` (FN-9)      |
//   | RunConfig   | its fields, where an application or an          |
//   |             | integration test injects it (RUN-6)             |
//
// Each property core declares is a `const` member function of its name,
// `clock.evaluation_time()`. A capability is not retained (TIME-8): each
// type borrows its view, and lives no longer than the hook it is made in.
// The operations are named as the compiler names a native: an exported one
// `fn_` and its name (`fn_log`), a candidate of an operator its name and the
// types of its parameters (`schedule_Alarm_duration`).
#pragma once

#include <hglrt/failure.h>
#include <hglrt/values.h>

#include <hgraph/runtime/global_state.h>
#include <hgraph/types/generated.h>
#include <hgraph/types/native_bundle.h>
#include <hgraph/types/value/value.h>

#include <any>
#include <array>
#include <concepts>
#include <cstddef>
#include <optional>
#include <source_location>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

// Its header is hgraph's full front end, which no public header takes.
namespace hgraph {
class Wiring;
}

namespace hglrt {

/// The hook a capability is used in (TIME-5): what may be asked of a
/// scheduler or an alarm depends on it (TIME-8: "A wake asked for with a
/// `duration` takes one more than zero, but in `start`, which takes zero
/// too").
enum class Hook { start, evaluation, stop };

// ---- The logger (CAP-2) ------------------------------------------------------

/// Core's `LogLevel`, its members in core's order (CAP-2: "`debug`, `info`,
/// `warning`, or `error`").
enum class LogLevel { debug, info, warning, error };

/// The names of core's `LogLevel` (values.h, `EnumNames`).
constexpr EnumNames<LogLevel, 4> hgl_enum(LogLevel) noexcept {
    return {"core::LogLevel",
            {{LogLevel::debug, "debug"},
             {LogLevel::info, "info"},
             {LogLevel::warning, "warning"},
             {LogLevel::error, "error"}}};
}

/// `Logger` (CAP-2), what `inject logger` binds: the run's logger, as the
/// hook's `hgraph::LoggerView` gives it.
class Logger {
  public:
    explicit Logger(hgraph::LoggerView view) noexcept : view_(view) {}

    /// `logger.level` (CAP-2: "the logger's current level"): the least level
    /// a record must be at to be written. hgraph's trace level is below
    /// `debug`, and is `debug`; its levels above `error`, and a logger that
    /// writes nothing, are `error`.
    [[nodiscard]] LogLevel level() const noexcept;

    /// The hgraph view it is made from.
    [[nodiscard]] const hgraph::LoggerView& view() const noexcept { return view_; }

  private:
    hgraph::LoggerView view_;
};

/// `log_message(logger: Logger, level: LogLevel, message: str)` (CAP-2):
/// "writes one record of `message` at `level`", through hgraph's logger, as
/// it is: a brace in it is text. A record below the logger's level is dropped.
void fn_log_message(const Logger& logger, LogLevel level, std::string_view message);

/// Core's private native `log`, which its `log_message` calls until core
/// declares `log_message` native itself (#2359).
inline void fn_log(const Logger& logger, LogLevel level, std::string_view message) {
    fn_log_message(logger, level, message);
}

// ---- The clock (CAP-3) -------------------------------------------------------

/// `Clock` (CAP-3), what `inject clock` binds: the engine's clock, as the
/// hook's `hgraph::EvaluationClockView` gives it. "It has no operation."
class Clock {
  public:
    explicit Clock(hgraph::EvaluationClockView view) noexcept : view_(view) {}

    /// `clock.evaluation_time`: the time of the current cycle. In `start`
    /// it is the run's start time, and in `stop` the last cycle's.
    [[nodiscard]] datetime evaluation_time() const noexcept { return view_.evaluation_time(); }
    /// `clock.now`: the engine's estimate of the wall clock's time.
    [[nodiscard]] datetime now() const noexcept { return view_.now(); }
    /// `clock.cycle_time`: the time spent in the current cycle so far.
    [[nodiscard]] duration cycle_time() const noexcept { return view_.cycle_time(); }
    /// `clock.next_cycle_evaluation_time`: the earliest time a cycle after
    /// this one could have.
    [[nodiscard]] datetime next_cycle_evaluation_time() const noexcept {
        return view_.next_cycle_evaluation_time();
    }

    /// The hgraph view it is made from.
    [[nodiscard]] const hgraph::EvaluationClockView& view() const noexcept { return view_; }

  private:
    hgraph::EvaluationClockView view_;
};

// ---- The scheduler (CAP-4) ---------------------------------------------------

/// The dropped datetime wakes of one node in a run (TIME-8, CAP-4, CAP-5).
class DroppedWakes {
    friend struct DroppedWakeLog;

  private:
    /// Warn on the first drop and count any further drops.
    void record(const hgraph::NodeView& node, datetime at);
    /// At stop, report the count of drops after the initial warning.
    void finish(const hgraph::NodeView& node) const;

    std::size_t count_{0};
};

/// Borrowed access to the node-local count. A drop uses the SDK's write
/// path and the stop report only reads.
struct DroppedWakeLog {
    enum class Operation { record, finish };

    const hgraph::NodeView* node{nullptr};
    void (*apply)(const hgraph::NodeView&, Operation, datetime){nullptr};

    template <class State, DroppedWakes State::*field>
    [[nodiscard]] static DroppedWakeLog bind(const hgraph::NodeView& node) noexcept {
        return {&node, [](const hgraph::NodeView& owner, Operation operation, datetime at) {
                    hgraph::State<State> state{owner.state()};
                    if (operation == Operation::record) {
                        (state.modify().*field).record(owner, at);
                    } else {
                        (state.ref().*field).finish(owner);
                    }
                }};
    }

    /// Record a drop where the timer is bound to the node's state.
    void record(datetime at) const noexcept;
    /// Report any further drops at this node's stop.
    void finish() const noexcept;
};

/// Report later drops on leaving a user-written stop hook, including drops
/// requested by that hook before an early return.
class DroppedWakeReport {
  public:
    explicit DroppedWakeReport(DroppedWakeLog log) noexcept : log_(log) {}
    DroppedWakeReport(const DroppedWakeReport&) = delete;
    DroppedWakeReport& operator=(const DroppedWakeReport&) = delete;
    ~DroppedWakeReport() { log_.finish(); }

  private:
    DroppedWakeLog log_;
};

/// `Scheduler` (CAP-4), what `inject scheduler` binds: the node's own
/// scheduler, hgraph's `NodeScheduler`, in the hook `hook`.
///
/// CAP-4 has a wake pending until it is delivered: `is_scheduled` is "True
/// while a wake is pending". hgraph's scheduler has it so: in the
/// evaluation a wake brings about, that wake is due and no longer pending,
/// so `is_scheduled`, `next_scheduled_time` and `un_schedule` with no tag
/// see only the wakes to come, and `is_scheduled_now` stays true for the
/// rest of that evaluation after `un_schedule` or `reset` in it (TIME-9).
///
/// hgraph withdraws a wake cancelled (`un_schedule`, `reset`) or replaced
/// under its tag from the node's schedule (hgraph#2083, in 0.9.36), so the
/// node is not evaluated for it. The generated code still runs a timer's
/// handlers only where a wake is due (TIME-3: "A wake by the scheduler or
/// alarm wakes the handlers ...").
class Scheduler {
  public:
    Scheduler(hgraph::NodeScheduler view, Hook hook, DroppedWakeLog drop_log = {});

    /// `scheduler.next_scheduled_time` (CAP-4): the time of the earliest
    /// pending wake, and null with none.
    [[nodiscard]] std::optional<datetime> next_scheduled_time() const noexcept;
    /// `scheduler.is_scheduled` (CAP-4): whether a wake is pending.
    [[nodiscard]] bool is_scheduled() const noexcept { return view_.is_scheduled(); }
    /// `scheduler.is_scheduled_now` (CAP-4): "whether a wake asked of the
    /// scheduler is due in the current evaluation, whether or not an input
    /// has ticked in it", which the language's `scheduled()` is (TIME-9). In
    /// `start` and `stop`, which are no evaluation, whether a wake is due at
    /// the hook's time, as hgraph has it: in `start`, one asked for with
    /// `0s` is.
    [[nodiscard]] bool is_scheduled_now() const noexcept { return view_.is_scheduled_now(); }

    /// The hgraph scheduler it is made from.
    [[nodiscard]] const hgraph::NodeScheduler& view() const noexcept { return view_; }
    /// The hook it is used in.
    [[nodiscard]] Hook hook() const noexcept { return hook_; }

    /// Record a stale dated request unless it is to be handled by the wall clock.
    [[nodiscard]] bool record_drop(datetime at, bool on_wall_clock) const;

  private:
    hgraph::NodeScheduler view_;
    Hook hook_;
    DroppedWakeLog drop_log_;
};

// The wall-clock option, `on_wall_clock: true`, is hgraph's own, as CAP-4
// has it: in a run in real time the request "is measured from ... the later
// of the evaluation time and `clock.now`", and "A wake of the option that is
// already due where it is asked for ... is not dropped: it comes in the next
// cycle, at the later of that time and the evaluation time plus the engine's
// smallest step, and in `start` at that time"; "In simulation the option
// changes nothing".

/// `schedule(capability: Scheduler, at: duration, tag: str? = null,
/// on_wall_clock: bool = false)` (CAP-4): asks for a wake `at` after the
/// current evaluation time, or with the wall-clock option in real time
/// after the later of it and `clock.now`. TIME-8: "A wake asked for with a
/// `duration` takes one more than zero, but in `start`, which takes zero too
/// ... A duration that is not admitted, a negative one in `start` included,
/// ... fails the call as the program runs, with
/// `schedule.non_positive_duration`". A wake
/// asked for under a tag replaces the pending wake of that tag. A tag is
/// any text, the empty one included: null is no tag (CAP-4: "a `str?` that
/// is null when omitted"), and hgraph keeps a wake under the empty tag as
/// under any other (hgraph#2001).
void schedule_Scheduler_duration_str__bool(const Scheduler& capability, duration at,
                                           const std::optional<str>& tag = std::nullopt,
                                           bool on_wall_clock = false,
                                           std::source_location where = std::source_location::current());

/// `schedule(capability: Scheduler, at: datetime, tag: str? = null,
/// on_wall_clock: bool = false)` (CAP-4): asks for a wake at `at`. In graph
/// time, an earlier wake or one at the current time outside `start` is
/// dropped and logged (TIME-8). An equal time in `start` requests the node's
/// first evaluation. Real-time wall-clock requests are handled by hgraph.
void schedule_Scheduler_datetime_str__bool(const Scheduler& capability, datetime at,
                                           const std::optional<str>& tag = std::nullopt,
                                           bool on_wall_clock = false);

/// `un_schedule(scheduler: Scheduler, tag: str? = null)` (CAP-4): "cancel a
/// pending wake": with no tag the earliest, with one the wake asked for
/// under it, where there is one.
void fn_un_schedule(const Scheduler& scheduler, const std::optional<str>& tag = std::nullopt);

/// `reset(scheduler: Scheduler)` (CAP-4): cancels every pending wake.
void fn_reset(const Scheduler& scheduler);

// ---- The alarm (CAP-5) -------------------------------------------------------

/// `Alarm` (CAP-5), what `inject alarm` binds: "a cheaper scheduler: best
/// effort, with nothing tracked, moved, or cancelled", in the hook `hook`.
/// It has no property. "`schedule(alarm, at)` asks for a wake ...; asking
/// again keeps the earliest": its one wake is kept under a tag of its own
/// in the node's own scheduler, hgraph's `NodeScheduler`, which keeps it
/// through an evaluation of the node at an input's tick before the wake is
/// due. hgraph's `SingleShotScheduler` keeps every wake asked of it
/// (hgraph 0.9.36), where CAP-5 keeps only the earliest. An alarm made in an
/// evaluation takes the wake due then, which is delivered and pending no
/// longer, as the scheduler takes it: a wake asked for in that evaluation
/// is kept whatever its time.
class Alarm {
  public:
    Alarm(hgraph::NodeScheduler view, Hook hook, DroppedWakeLog drop_log = {});

    /// The hgraph scheduler it is made from.
    [[nodiscard]] const hgraph::NodeScheduler& view() const noexcept { return view_; }
    /// The hook it is used in.
    [[nodiscard]] Hook hook() const noexcept { return hook_; }

    /// Whether the alarm's wake was due on entry to this evaluation.
    [[nodiscard]] bool was_due() const noexcept { return was_due_; }

    /// Record a stale dated request.
    void record_drop(datetime at) const;

  private:
    hgraph::NodeScheduler view_;
    Hook hook_;
    DroppedWakeLog drop_log_;
    bool was_due_{};
};

/// `schedule(capability: Alarm, at: duration)` (CAP-5): asks for a wake `at`
/// after the current evaluation time. "What may be asked of it is what
/// CAP-4 says may be asked of the scheduler, alike: a `duration` more than
/// zero, or zero in `start`"; another fails with
/// `schedule.non_positive_duration` (TIME-8).
void schedule_Alarm_duration(const Alarm& capability, duration at,
                             std::source_location where = std::source_location::current());

/// `schedule(capability: Alarm, at: datetime)` (CAP-5): asks for a wake at
/// `at`; "a `datetime` before the current evaluation time is dropped", and
/// one at it as the scheduler drops one. A wake still pending at `at` or
/// before it is kept, and one later is replaced: "asking again keeps the
/// earliest".
void schedule_Alarm_datetime(const Alarm& capability, datetime at);

// ---- The global store (CAP-6) ------------------------------------------------

/// The run's recording key (CRUN-8).
inline constexpr std::string_view run_output = "run.output";

/// Validate a user store key where its value is fixed (CAP-6).
void require_store_key(std::string_view key, std::source_location where);

/// Hand a key on to a store operation, checked as the operation is
/// evaluated (CAP-6, TIME-8): every operation checks its key every time.
/// Source checking and attachment only fail a reserved key earlier.
/// The original value and its lifetime are kept.
template <typename Key>
decltype(auto) checked_store_key(
    Key&& key, std::source_location where = std::source_location::current()) {
    require_store_key(key, where);
    return std::forward<Key>(key);
}

/// Check a projected hook key at attachment, the earlier place for a key
/// the graph fixes. A failed read keeps the hook's own failure handling and
/// control flow (ERR-5, ERR-12, ERR-15).
template <typename Read>
void prepare_store_key(Read read, std::source_location where) {
    str key;
    const auto before = failures_raised();
    try {
        key = read();
    } catch (const Failure&) {
        discard_handled_failure(before);
        return;
    }
    require_store_key(key, where);
}

/// `GlobalState` (CAP-6), what `inject global_state` binds: the run's store,
/// "a run-wide store of ordinary values under string keys", as hgraph's
/// `GlobalStateView` gives it to a node's hook and, where a graph is built,
/// to its wiring (FN-9). It has no property.
class GlobalState {
  public:
    explicit GlobalState(hgraph::GlobalStateView view) noexcept : view_(view) {}

    /// The hgraph view it is made from.
    [[nodiscard]] const hgraph::GlobalStateView& view() const noexcept { return view_; }

  private:
    hgraph::GlobalStateView view_;
};

/// The run's store, for the graph that `wiring` wires (FN-9). hgraph gives the
/// wiring of a child graph a store of its own and refuses a child that writes
/// there, so a child's is that of the root graph around it.
[[nodiscard]] GlobalState run_store(hgraph::Wiring& wiring);

namespace detail {
/// Has the store of `root`, the wiring of a run's root graph, be what
/// [`run_store`] gives on this thread while it lives: the children are wired
/// inside it, before the run (FN-3).
class RootWiring {
  public:
    explicit RootWiring(hgraph::Wiring& root) noexcept;
    ~RootWiring();
    RootWiring(const RootWiring&) = delete;
    RootWiring& operator=(const RootWiring&) = delete;

  private:
    hgraph::Wiring* before_;
};

/// What a call on the store does with its key.
enum class StoreAccess { has, get, put };

/// One call on the store that a continuation made, and what it gave.
struct StoreCall {
    StoreAccess access;
    std::string key;
    std::any given;
};
} // namespace detail

/// What follows a returning `if` or `switch` over a connection, where several
/// of its branches reach it (CTRL-5). Each branch is a graph of its own and wires
/// a copy, and wiring evaluates each statement once (FN-3). This stands around
/// the wiring of the branches, and each copy inside a [`Continuation`] of the
/// same `id`. The first copy wired makes its calls on the store. The ordinary
/// values of the others are the same, so each of their calls gives what the
/// first one's gave and does nothing.
class SharedContinuation {
  public:
    explicit SharedContinuation(std::size_t id) noexcept;
    ~SharedContinuation();
    SharedContinuation(const SharedContinuation&) = delete;
    SharedContinuation& operator=(const SharedContinuation&) = delete;

  private:
    friend class Continuation;
    friend struct ContinuedCalls;

    std::size_t id_;
    SharedContinuation* outer_;
    mutable std::vector<detail::StoreCall> calls_{};
    mutable bool wired_ = false;
};

/// One copy, while it is wired, of what the innermost [`SharedContinuation`] of
/// `id` stands for.
class Continuation {
  public:
    explicit Continuation(std::size_t id);
    ~Continuation();
    Continuation(const Continuation&) = delete;
    Continuation& operator=(const Continuation&) = delete;

  private:
    friend struct ContinuedCalls;

    Continuation* outer_;
    const SharedContinuation* of_;
    bool repeats_;
    mutable std::size_t next_ = 0;
};

/// The calls on the store of the continuations being wired on this thread.
struct ContinuedCalls {
    /// Whether a call may be one of a continuation, or stand beside one. False
    /// in a node's hook.
    [[nodiscard]] static bool any() noexcept;
    /// What the first copy's call gave, where this one repeats it, and
    /// otherwise null. Fails where this one is a branch's own and belongs before
    /// a continuation that is wired already and uses the same key.
    [[nodiscard]] static const std::any* repeated(detail::StoreAccess access, std::string_view key);
    /// Keeps what the call that `repeated` was last asked for gave.
    static void keep(detail::StoreAccess access, std::string_view key, const std::any& given);
};

namespace detail {
/// The call `made` on the store under `key`, or what it gave in the first copy
/// of the continuation that is being wired (FN-3, CTRL-5).
template <class Made>
std::invoke_result_t<Made> store_call(StoreAccess access, std::string_view key, Made made) {
    using Given = std::invoke_result_t<Made>;
    if (!ContinuedCalls::any()) {
        return made();
    }
    if (const std::any* const given = ContinuedCalls::repeated(access, key)) {
        return std::any_cast<Given>(*given);
    }
    Given given = made();
    ContinuedCalls::keep(access, key, given);
    return given;
}
} // namespace detail

/// Forward declaration of the list-field value schema (`structs.h`) so the
/// store traits below can recognize bundled structs with list fields.
template <class E, std::size_t N>
struct list_value;

namespace detail {
/// What the store holds for a value of `V` that hgraph does not pack and
/// unpack as a native value (CAP-6: "a run-wide store of ordinary values
/// under string keys"): the value itself, in a type of the library's own,
/// which hgraph keeps whole as an atomic, one for each `V`.
///
/// A bundled struct (`hgraph::native_bundle<V>`) whose schema and fields
/// hgraph can pack and unpack whole (`store_as_bundle<V>`) is stored directly
/// as its own nominal bundle `hgraph::Value` (hgraph#1834), and a tuple or a
/// fixed list whose parts hgraph packs (`store_as_container<V>`) as its native
/// value (hgraph#2000). `Stored<V>` stays for sets, dictionaries, deltas,
/// scalars, non-bundled structs and every other tuple and list, so `get`
/// gives back the exact type that was put. hgraph maps only standard
/// containers to its native kinds, and the library's sets, dictionaries and
/// lists are its own.
template <class V>
struct Stored {
    V value{};
};

/// True where `T` is a scalar whose schema hgraph registers directly via
/// `scalar_name<T>` or `named_enum<T>` (an atomic field `Value{v}` and
/// `checked_as<T>()` handle without a wrapper).
template <class T>
concept store_bundle_scalar =
    requires { hgraph::static_schema_detail::scalar_name<T>::value; } || named_enum<T>;

template <class T>
struct store_as_bundle_impl : std::false_type {};

/// True where `T` is a bundled struct that hgraph packs into a
/// `NominalBundle` value (`hgraph::Value{v}`) and unpacks back
/// (`ValueView::checked_as<T>()`) without `Stored<T>`. A generic struct
/// carries a partial `hgraph::native_bundle` specialization even when
/// instantiated with a type hgraph has no native scalar schema for (such as a
/// set, dictionary, tuple, delta or optional list); those fall back to
/// `Stored<T>`.
template <class T>
inline constexpr bool store_as_bundle = store_as_bundle_impl<T>::value;

/// Whether `S` is a concrete schema argument supported by
/// `hgraph::scalar_descriptor<S>::value_meta()` inside a `NominalBundle`.
template <class S>
struct store_bundle_schema_arg : std::false_type {};

template <store_bundle_scalar S>
struct store_bundle_schema_arg<S> : std::true_type {};

template <class Inner>
struct store_bundle_schema_arg<hgraph::Optional<Inner>> : store_bundle_schema_arg<Inner> {};

template <class Elem, std::size_t N>
struct store_bundle_schema_arg<list_value<Elem, N>> : store_bundle_schema_arg<Elem> {};

template <hgraph::fixed_string Namespace, hgraph::fixed_string LocalName, bool Abstract, class... Parents,
          class... Args, class... Fields>
struct store_bundle_schema_arg<hgraph::NominalBundle<Namespace, LocalName, Abstract,
                                                     hgraph::BundleParents<Parents...>,
                                                     hgraph::BundleArguments<Args...>, Fields...>>
    : std::bool_constant<(!Abstract) && (store_bundle_schema_arg<Parents>::value && ...) &&
                         (store_bundle_schema_arg<Args>::value && ...) &&
                         (store_bundle_schema_arg<typename Fields::schema>::value && ...)> {};

template <class T>
    requires hgraph::NativeBundleValue<T>
struct store_bundle_schema_arg<T> : store_as_bundle_impl<T> {};

/// Whether a list field's element `(Elem, Schema)` is supported by
/// `list_member_value` and `list_member_read` (`structs.h`).
template <class Elem, class Schema>
struct store_list_element : std::false_type {};

template <store_bundle_scalar T>
struct store_list_element<T, T> : std::true_type {};

template <class T, class Schema>
    requires(hgraph::NativeBundleValue<T> && std::same_as<Schema, typename hgraph::native_bundle<T>::schema>)
struct store_list_element<T, Schema> : store_as_bundle_impl<T> {};

template <class Payload, class Inner>
struct store_list_element<std::optional<Payload>, hgraph::Optional<Inner>>
    : store_list_element<Payload, Inner> {};

template <class Elem, class ElemSchema>
struct store_list_element<list<Elem>, list_value<ElemSchema, hgraph::unbounded_tsl_size>>
    : store_list_element<Elem, ElemSchema> {};

template <class Elem, std::size_t N, class ElemSchema>
struct store_list_element<std::array<Elem, N>, list_value<ElemSchema, N>>
    : store_list_element<Elem, ElemSchema> {};

/// Whether a bundle field `(Member, Schema)` is supported by
/// `hgraph::native_bundle_detail::field_access` (`native_bundle_impl.h`,
/// `structs.h`).
template <class Member, class Schema>
struct store_bundle_field : std::false_type {};

template <store_bundle_scalar T>
struct store_bundle_field<T, T> : std::true_type {};

template <class T, class Schema>
    requires(hgraph::NativeBundleValue<T> && std::same_as<Schema, typename hgraph::native_bundle<T>::schema>)
struct store_bundle_field<T, Schema> : store_as_bundle_impl<T> {};

// `field_access<std::optional<Payload>, Optional<Inner>>` packs `*value` with
// `Value{*value}`, which matches scalar/enum and nested bundled struct fields,
// not list or nested optional fields.
template <store_bundle_scalar Payload>
struct store_bundle_field<std::optional<Payload>, hgraph::Optional<Payload>> : std::true_type {};

template <class Payload, class Inner>
    requires(hgraph::NativeBundleValue<Payload> &&
             std::same_as<Inner, typename hgraph::native_bundle<Payload>::schema>)
struct store_bundle_field<std::optional<Payload>, hgraph::Optional<Inner>> : store_as_bundle_impl<Payload> {};

template <class Elem, class ElemSchema>
struct store_bundle_field<list<Elem>, list_value<ElemSchema, hgraph::unbounded_tsl_size>>
    : store_list_element<Elem, ElemSchema> {};

template <class Elem, std::size_t N, class ElemSchema>
struct store_bundle_field<std::array<Elem, N>, list_value<ElemSchema, N>>
    : store_list_element<Elem, ElemSchema> {};

template <class T, class Schema>
struct store_bundle_matches : std::false_type {};

template <class T, hgraph::fixed_string Namespace, hgraph::fixed_string LocalName, bool Abstract,
          class... Parents, class... Args, class... Fields>
    requires(!Abstract && std::is_aggregate_v<T> &&
             std::tuple_size_v<std::remove_cvref_t<decltype(hgraph::native_bundle<T>::members)>> ==
                 sizeof...(Fields))
struct store_bundle_matches<T, hgraph::NominalBundle<Namespace, LocalName, Abstract,
                                                     hgraph::BundleParents<Parents...>,
                                                     hgraph::BundleArguments<Args...>, Fields...>> {
    template <std::size_t I>
    using member_t =
        std::remove_cvref_t<decltype(std::declval<T&>().*std::get<I>(hgraph::native_bundle<T>::members))>;

    template <std::size_t... I>
    static constexpr bool fields_ok(std::index_sequence<I...>) noexcept {
        return (store_bundle_field<member_t<I>, typename Fields::schema>::value && ...);
    }

    static constexpr bool value = (store_bundle_schema_arg<Parents>::value && ...) &&
                                  (store_bundle_schema_arg<Args>::value && ...) &&
                                  fields_ok(std::index_sequence_for<Fields...>{});
};

template <class T>
    requires hgraph::NativeBundleValue<T>
struct store_as_bundle_impl<T>
    : std::bool_constant<store_bundle_matches<T, typename hgraph::native_bundle<T>::schema>::value> {};

template <class T>
struct store_as_container_impl : std::false_type {};

/// True where `T` is a tuple or a fixed list that the store holds as
/// hgraph's native value: each part a scalar hgraph names (`timezone` among
/// them), an enum, a struct stored as its bundle, or such a tuple or fixed
/// list itself. An unsized list part is not one, nor a nullable part, which
/// keeps a tuple's delta, a tuple of nullables (TYPE-16), in `Stored`; nor is
/// an empty tuple or fixed list. This is not the boundary of a native
/// configuration
/// (emit/configuration.rs).
template <class T>
inline constexpr bool store_as_container = store_as_container_impl<T>::value;

template <class T>
struct store_container_part
    : std::bool_constant<native_leaf<T> || store_as_bundle<T> || store_as_container<T>> {};

template <class First, class... Rest>
struct store_as_container_impl<std::tuple<First, Rest...>>
    : std::bool_constant<(store_container_part<First>::value && ... && store_container_part<Rest>::value)> {};
template <class T, std::size_t N>
struct store_as_container_impl<std::array<T, N>> : std::bool_constant<(N > 0) && store_container_part<T>::value> {
};

/// True where the store holds a `V` as hgraph's native value of it.
template <class V>
inline constexpr bool store_as_native = store_as_bundle<V> || store_as_container<V>;

/// True where `held` is a live value of the native schema of `V`, and so of
/// no other type: a tuple's and a fixed list's schemas differ, as do their
/// parts' (CAP-6).
template <class V>
bool holds_native(const hgraph::ValueView& held) {
    return held.valid() && held.schema() == hgraph::scalar_descriptor<V>::value_meta();
}

/// Registers `Stored<V>` with hgraph, the first time one is put.
template <class V>
void store_registered() {
    static const hgraph::ValueTypeMetaData* const registered =
        hgraph::TypeRegistry::instance().register_scalar<Stored<V>>();
    (void)registered;
}

/// The error of a read of the store under `key`, which holds nothing.
error store_missing(std::string_view key);
/// The error of a read or write under `key`, which holds another type.
error store_type(std::string_view key);
} // namespace detail

// CAP-6: "`get<V>(global_state, key)` is the value under `key`, of the type
// the call writes or its place expects; an absent key gives `value.missing_key`.
// `has(global_state, key)` is whether the key holds a value.
// `put(global_state, key, value)` puts one there. A key keeps the type of its
// first value: a `put` of another type is rejected where the two are in one
// program, and fails otherwise. Reading or writing the store wakes no node."

/// `has(store: GlobalState, const key: str) -> bool`: whether `key` holds a
/// value (CAP-6).
bool has_GlobalState_str(const GlobalState& store, std::string_view key);

/// `get<V>(store: GlobalState, const key: str) -> result<V, error>`: a
/// copy of the value or an error (CAP-6). A held null is a success.
template <class V>
result<V> get_store_result(const GlobalState& store, std::string_view key) {
    return detail::store_call(detail::StoreAccess::get, key, [&]() -> result<V> {
        if (!store.view().contains(key)) {
            return std::unexpected(detail::store_missing(key));
        }
        if constexpr (detail::store_as_native<V>) {
            const hgraph::ValueView held = store.view().get(key);
            if (!detail::holds_native<V>(held)) {
                return std::unexpected(detail::store_type(key));
            }
            return result<V>{std::in_place, held.template checked_as<V>()};
        } else {
            const detail::Stored<V>* held = store.view().get(key).template try_as<detail::Stored<V>>();
            if (held == nullptr) {
                return std::unexpected(detail::store_type(key));
            }
            return result<V>{std::in_place, held->value};
        }
    });
}

/// The value of a store result where the runtime's own caller requires
/// it (CAP-6, ERR-15).
template <class V>
V get_GlobalState_str(const GlobalState& store, std::string_view key,
                      std::source_location where = std::source_location::current()) {
    return require_result(get_store_result<V>(store, key), where);
}

/// `put<V>(store: GlobalState, const key: str, value: V)`: puts a copy of
/// `value` under `key`, which keeps the type of its first value (CAP-6).
template <class V>
void put_GlobalState_str_V(const GlobalState& store, std::string_view key, const V& value,
                           std::source_location where = std::source_location::current()) {
    // It gives nothing, which is kept as true.
    (void)detail::store_call(detail::StoreAccess::put, key, [&] {
        if constexpr (detail::store_as_native<V>) {
            if (store.view().contains(key) && !detail::holds_native<V>(store.view().get(key))) {
                raise(detail::store_type(key), where);
            }
            store.view().set(key, hgraph::Value{value});
        } else {
            if (store.view().contains(key) && store.view().get(key).template try_as<detail::Stored<V>>() == nullptr) {
                raise(detail::store_type(key), where);
            }
            detail::store_registered<V>();
            store.view().set(key, hgraph::Value{detail::Stored<V>{value}});
        }
        return true;
    });
}

// ---- The run's configuration (CAP-7) -----------------------------------------

/// `RunConfig` (CAP-7), what `inject run_config` binds in an application and
/// in an integration test (the language's RUN-6): the configuration of the run
/// as it is supplied, each field null where it is left out, and not as the run
/// resolves it (`testing::resolved`). It is a value, made where it is injected
/// from what supplies it, and has no operation.
class RunConfig {
  public:
    /// The fields, in the order core declares them.
    struct Fields {
        std::optional<datetime> start{};
        std::optional<datetime> end{};
        std::optional<duration> length{};
    };

    /// The configuration that has `fields`.
    explicit RunConfig(Fields fields) noexcept : fields_(fields) {}

    /// `run_config.start`: the start supplied, null where none is.
    [[nodiscard]] std::optional<datetime> start() const noexcept { return fields_.start; }
    /// `run_config.end`: the end supplied, null where none is.
    [[nodiscard]] std::optional<datetime> end() const noexcept { return fields_.end; }
    /// `run_config.length`: the length supplied, null where none is.
    [[nodiscard]] std::optional<duration> length() const noexcept { return fields_.length; }

  private:
    Fields fields_;
};

} // namespace hglrt

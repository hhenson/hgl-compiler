// HGL's execution failures, as hgraph carries them.
//
// ERR-1 keeps four outcomes apart: a source rejection (the compiler's), an
// execution failure, ordinary result data, and a test or infrastructure
// failure. An execution failure is thrown as hgraph's `ExecutionFailure`,
// carrying a `CanonicalError`: the code the catalogue gives it, or none, and
// its message. hgraph adds the node, the phase and the evaluation time where
// the failure leaves a node (ERR-4: "On first graph failure, attach original
// node identity, phase, and evaluation time"). The failure this library
// throws, `Failure`, also holds where in the source it was raised: the call
// of the native or the checked read that raised it, as `std::source_location`
// gives it at that call (the HGL file and line where the generated code
// places them with `#line`).
//
// An `error` extends the SDK payload with private provenance (ERR-4). A
// `result<T, error>` is a `std::expected` of it (ERR-2), which hgraph's
// `NodeResult<T>` is too.
#pragma once

#include <hglrt/value_text.h>
#include <hglrt/values.h>

#include <hgraph/runtime/canonical_error.h>

#include <cstdint>
#include <exception>
#include <expected>
#include <optional>
#include <source_location>
#include <string>
#include <string_view>
#include <utility>

namespace hglrt {

/// ERR-17: a false expectation also names the guard in the declaration.
struct Place {
    std::source_location where{};
    std::source_location expectation{};
};

/// ERR-4: private provenance travels with the value. Only code and
/// message participate in equality, hashing and HGL text.
struct error {
    std::optional<std::string> code;
    std::string message;
    std::optional<hgraph::ErrorContext> context;
    Place place{};

    static error from_sdk(const hgraph::CanonicalError& value, Place place = {}) {
        return {value.code, value.message, value.context, place};
    }

    operator hgraph::CanonicalError() const {
        return {.code = code, .message = message, .context = context};
    }

    bool operator==(const error& other) const {
        return code == other.code && message == other.message;
    }
};

/// FN-3, ERR-17.5: hgraph keeps the first configuration of an interned
/// node. Its call location never distinguishes otherwise equal calls.
struct Caller {
    std::source_location where{};
    bool operator==(const Caller&) const { return true; }
};

/// ERR-17.3-4: save the call across native code and core. User bodies
/// start their own operations, but keep the caller for their guards.
class CallSite {
  public:
    inline static thread_local std::source_location current{};
    explicit CallSite(std::source_location at) : previous(std::exchange(current, at)) {}
    ~CallSite() { current = previous; }
    CallSite(const CallSite&) = delete;
    CallSite& operator=(const CallSite&) = delete;
    const std::source_location previous;
};

[[noreturn]] void failed_expect(std::string_view code, std::string message,
                                std::source_location call, std::source_location declaration);

/// `result<T, error>` (ERR-2): a success holding a `T`, or a failure holding
/// an `error`.
template <class T>
using result = std::expected<T, error>;

/// The execution codes of the catalogue this library raises (the language's
/// errors chapter, "Execution code").
namespace codes {
/// A read needs a value that is not there: a payload, a child that is not
/// valid, a whole that is not all valid (TIME-1, ERR-14).
inline constexpr std::string_view unset_read = "value.unset_read";
/// A write that gives a value to an output, or to a part of one, that the
/// same evaluation has invalidated (TIME-7, END-4).
inline constexpr std::string_view write_after_invalidate = "value.write_after_invalidate";
/// A nullable value held null at a place requiring its payload (ERR-12).
inline constexpr std::string_view null_read = "value.null";
/// An enum construction whose number or name is no member's (TYPE-7).
inline constexpr std::string_view enum_no_member = "enum.no_member";
/// A `switch` with no `default` whose selector no case has (CTRL-6).
inline constexpr std::string_view switch_unmatched = "switch.unmatched";
/// A whole value, a test or a cast of a connection whose struct the graph does
/// not know (TIME-9a).
inline constexpr std::string_view struct_unknown = "struct.unknown";
/// An ordinary list index below the negative of its size or at or past
/// its size, where a read or assignment evaluates it (EXPR-3, EXPR-7).
inline constexpr std::string_view index_out_of_range = "value.index_out_of_range";
/// TYPE-16e, ERR-18: publication would change a fixed size.
inline constexpr std::string_view size_mismatch = "value.size_mismatch";
/// TST-7, ERR-19: an input precedes the resolved start.
inline constexpr std::string_view trace_before_start = "trace.before_start";
/// A strict dictionary lookup or a read of an absent global store key (ERR-6, CAP-6).
inline constexpr std::string_view missing_key = "value.missing_key";
/// A struct's delta names in `removed` what is no field of it (TYPE-16i).
inline constexpr std::string_view no_field = "value.no_field";
/// An `any` holding an `f64`, or a value holding one, given as a set element or dictionary key (TYPE-1).
inline constexpr std::string_view key_unstable = "key.unstable";
/// A get or put expects another type than a global store entry holds (CAP-6).
inline constexpr std::string_view store_key_type = "store.key_type";
/// A program tries to use the run's own recording key (CAP-6, CRUN-8).
inline constexpr std::string_view store_reserved_key = "store.reserved_key";
/// Graph calls wired one inside another past the bound (FN-3, `composing.h`).
inline constexpr std::string_view graph_depth_limit = "graph.depth_limit";
/// The layouts of one call into a round of a dispatch past the bound (GEN-39g.6,
/// `rounds.h`).
inline constexpr std::string_view graph_instance_limit = "graph.instance_limit";
/// A result outside its type's range (NUM-2, OPS-10), and text repeated a
/// count below zero (OPS-1).
inline constexpr std::string_view out_of_range = "numeric.out_of_range";
/// A zero divisor under `.fail`, or `?` on the `err` of one under `.error`
/// (NUM-3, NUM-9).
inline constexpr std::string_view division_by_zero = "numeric.division_by_zero";
/// A tolerance for `==` or `!=` is negative or non-finite (NUM-4).
inline constexpr std::string_view invalid_tolerance = "numeric.invalid_tolerance";
/// A literal's zone that the provider does not have, or an offset that is
/// not the zone's at the written instant (LEX-12).
inline constexpr std::string_view zone_resolution = "date_time.zone_resolution";
/// A conversion that cannot be made (OPS-7, OPS-8).
inline constexpr std::string_view invalid_conversion = "convert.invalid";
/// A sum or a difference of a tenor of business days and one of months and
/// days (TEN-2).
inline constexpr std::string_view mixed_units = "tenor.mixed_units";
/// A source's `yield` after a negative duration (SOURCE-2).
inline constexpr std::string_view negative_duration = "yield.negative_duration";
/// A source's `yield` at a time that is not after the one before (SOURCE-3).
inline constexpr std::string_view non_increasing_time = "yield.non_increasing_time";
/// A wake asked of a scheduler or an alarm with a duration that is not more
/// than zero, or one below zero in `start` (TIME-8, CAP-4, CAP-5).
inline constexpr std::string_view non_positive_duration = "schedule.non_positive_duration";
/// A run's configuration with both an `end` and a `length` (CRUN-2).
inline constexpr std::string_view end_and_length = "run.end_and_length";
/// A run starts too early or ends too late (CRUN-3).
inline constexpr std::string_view run_bounds = "run.bounds";
} // namespace codes

/// The value `error(message: message, code: code)` (ERR-4): an error with no
/// context.
error make_error(std::string message, std::optional<std::string> code = std::nullopt);

namespace detail {
struct CaptureRun;

/// Tells the run under way when the exception that holds this is destroyed. A
/// run so knows a failure that left its node from one that was handled there.
/// The SDK drops the exception and hands on its error alone.
class RaiseTrace {
  public:
    RaiseTrace() = default;
    RaiseTrace(CaptureRun* run, std::uint64_t sequence) noexcept : run_(run), sequence_(sequence) {}
    RaiseTrace(const RaiseTrace& other) noexcept;
    RaiseTrace& operator=(const RaiseTrace&) = delete;
    ~RaiseTrace();

  private:
    CaptureRun* run_ = nullptr;
    std::uint64_t sequence_ = 0;
};
} // namespace detail

/// An HGL execution failure (ERR-1): hgraph's `ExecutionFailure`, carrying
/// the error it fails with, and the place in the source it was raised at.
class Failure : public hgraph::ExecutionFailure {
  public:
    /// The failure with `failure`, raised at `where`. (In the class, `error`
    /// names hgraph's accessor of the error; the type is named in full.)
    Failure(hglrt::error failure, std::source_location where);

    /// Where it was raised: the call of what raised it.
    [[nodiscard]] const std::source_location& where() const noexcept { return place_.where; }

    [[nodiscard]] Place place() const noexcept { return place_; }

  private:
    Place place_;
    detail::RaiseTrace trace_;
};

/// How many failures this thread has raised, including failures that were handled.
[[nodiscard]] std::uint64_t failures_raised() noexcept;

/// Failure count for detecting a potentially skipped evaluation (ERR-8).
/// A capture that takes a failure excludes all that were raised in that
/// evaluation of its part, which is over. One handled where it was raised is
/// excluded once it is discarded.
[[nodiscard]] std::uint64_t failures_interrupting_evaluation() noexcept;

/// ERR-4, ERR-17: discard a locally handled raise without disturbing
/// a failure already pending when the handled operation began. `before` is
/// `failures_raised()` from that time. The raise interrupted no evaluation
/// (ERR-8). A handled operation holds no other one and no capture, whose
/// failures would then be excluded twice.
void discard_handled_failure(std::uint64_t before) noexcept;

/// Counts `failure`, which is raised as hgraph's own exception and not as a
/// `Failure`, which counts itself. Call it as the last thing before the throw.
/// Call it again before a kept one is thrown again: without it, the error can get
/// the place of an equal `Failure` that is held (ERR-17).
void count_failure(const hgraph::CanonicalError& failure);

/// Fails with the catalogued execution code `code` and `message` (ERR-1).
[[noreturn]] void fail(std::string_view code, std::string message,
                       std::source_location where = std::source_location::current());

/// Fails with `message` and no code: a failure the catalogue has no code for,
/// which still fails and satisfies no coded expectation (the errors chapter:
/// "Unlisted failures still fail; they cannot satisfy a coded expectation").
[[noreturn]] void fail_uncoded(std::string message,
                               std::source_location where = std::source_location::current());

/// Fails with `failure` as it is, its context kept (ERR-5). A retained
/// error keeps its first provenance (ERR-8).
[[noreturn]] void raise(error failure, std::source_location where = std::source_location::current());

/// The error returned from the enclosing fallible value function (ERR-5).
/// A function catches only its own typed propagation, leaving execution
/// failures and errors from the runtime to their surrounding phase.
template <class E>
struct return_error {
    E value;
};

/// Read a result as its success value, returning the failure from the
/// enclosing fallible value function (ERR-5 and ERR-15).
template <class T, class E>
T propagate(std::expected<T, E> held) {
    if (!held) {
        throw return_error<E>{std::move(held).error()};
    }
    return *std::move(held);
}

/// Read a result as its success value, raising its original error if
/// the result is a failure (ERR-5 and ERR-15).
template <class T>
T require_result(result<T> held, std::source_location where = std::source_location::current()) {
    if (!held) {
        raise(std::move(held).error(), where);
    }
    return *std::move(held);
}

/// ERR-17.3: the projection belongs to the call, even when a source
/// publishes a pending yield. Failure preserves a captured place first.
template <class T>
T require_called_result(result<T> held, std::source_location caller) {
    const CallSite site{caller};
    return require_result(std::move(held), caller);
}

/// Take the nullable form of a result (ERR-15): null for a failure. A
/// connection whose success is nullable already takes it too, and gives its
/// success's null as null.
/// The form is `nullable_of<T>`: an optional, or the `recursive<T>` of a
/// struct that holds itself (TYPE-6), which the compiler names.
template <class T>
typename nullable_of<T>::type result_or_null(result<T> held) {
    if (!held) {
        return std::nullopt;
    }
    return *std::move(held);
}

/// Read a nullable value or raise `value.null` in the current phase (ERR-12).
template <class T>
T require_non_null(std::optional<T> held,
                   std::source_location where = std::source_location::current()) {
    if (!held) {
        fail(codes::null_read, "a null value was read", where);
    }
    return *std::move(held);
}

/// What the place `held` of a nullable holds, to be written where it is, as
/// `data += piece` does (EXPR-3, GEN-20g): a null raises `value.null` (ERR-12).
/// Both std::optional and recursive<T> provide mutable payload access.
template <class Nullable>
auto& non_null_place(Nullable& held, std::source_location where = std::source_location::current()) {
    if (!held.has_value()) {
        fail(codes::null_read, "a null value was read", where);
    }
    return *held;
}

/// GEN-20g, ERR-12: mutable payload access in a fallible value function.
template <class Nullable>
auto& propagate_non_null_place(Nullable& held) {
    if (!held.has_value()) {
        throw return_error<error>{make_error("a null value was read", std::string{codes::null_read})};
    }
    return *held;
}

/// Read a nullable value where a null returns a failure from a fallible
/// value function (ERR-5 and ERR-12).
template <class T>
T propagate_non_null(std::optional<T> held) {
    if (!held) {
        throw return_error<error>{make_error("a null value was read", std::string{codes::null_read})};
    }
    return *std::move(held);
}

/// [`require_non_null`], of a recursive nullable (TYPE-6), which the
/// compiler writes as `recursive<T>` and not as an optional.
template <class T>
T require_non_null(recursive<T> held,
                   std::source_location where = std::source_location::current()) {
    if (!held.has_value()) {
        fail(codes::null_read, "a null value was read", where);
    }
    return *std::move(held);
}

/// [`propagate_non_null`], of a recursive nullable (TYPE-6).
template <class T>
T propagate_non_null(recursive<T> held) {
    if (!held.has_value()) {
        throw return_error<error>{make_error("a null value was read", std::string{codes::null_read})};
    }
    return *std::move(held);
}

/// The HGL error that `failure` carries, where it is an HGL failure or
/// nests one, as hgraph rethrows a node's failure inside an error of its
/// own: the outermost such error, which has the context hgraph gave it.
/// None for any other failure.
[[nodiscard]] std::optional<error> carried_error(const std::exception& failure);

/// ERR-17: where this failure or a failure it nests was raised. The run
/// restores the first event's place when the SDK replaced its exception.
[[nodiscard]] std::optional<std::source_location> raised_at(const std::exception& failure);

/// ERR-17: the place of a failure that more than one raise can account for. It
/// goes with the error as a place does, so that no later one replaces it.
[[nodiscard]] std::source_location unknown_site() noexcept;

/// `failure` as a person reads it: an HGL failure's code and message, the
/// node, phase and evaluation time hgraph gave it, and the HGL file and line
/// it was raised at, where the generated code set them (`#line`): a place
/// in this library or in the generated code of a test's body is not said;
/// any other failure's own text.
[[nodiscard]] std::string describe(const std::exception& failure);

/// An `error`'s name, hash and text (ERR-4), as the library names a type,
/// hashes a value (`hash_of`, values.h) and writes one (`value_text.h`):
/// `error(message: "m", code: "c")`, its code where it has one. Its context
/// is no part of its text or hash, as it is none of its equality
/// ("Equality excludes provenance").
template <>
struct value_form<error> {
    static std::string name() { return "error"; }
    /// The hash of its code and its message, which its equality compares.
    static std::size_t hash(const error& value) {
        return detail::combined(::hglrt::hash_of(value.code), ::hglrt::hash_of(value.message));
    }
    static std::string text(const error& value) {
        std::string text = "error(message: " + hglrt::text_of(value.message);
        if (value.code.has_value()) {
            text += ", code: " + hglrt::text_of(*value.code);
        }
        return text + ")";
    }
};

/// A result's name, hash and text (ERR-2): `result<i64, error>`; `ok(2)`,
/// `err(error(message: "m"))`.
template <class V, class E>
struct value_form<std::expected<V, E>> {
    static std::string name() { return "result<" + type_name<V>() + ", " + type_name<E>() + ">"; }
    /// The hash of its tag and its payload, which its equality compares.
    static std::size_t hash(const std::expected<V, E>& value) {
        if (value.has_value()) {
            if constexpr (std::is_void_v<V>) {
                return 1;
            } else {
                return detail::combined(1, ::hglrt::hash_of(*value));
            }
        }
        return detail::combined(2, ::hglrt::hash_of(value.error()));
    }
    static std::string text(const std::expected<V, E>& value) {
        if (value.has_value()) {
            if constexpr (std::is_void_v<V>) {
                return "ok()";
            } else {
                return "ok(" + hglrt::text_of(*value) + ")";
            }
        }
        return "err(" + hglrt::text_of(value.error()) + ")";
    }
};

} // namespace hglrt

// ERR-4: the capture boundary converts the SDK payload once. Ordinary
// temporal copies thereafter carry each error's own place, even for
// errors that compare equal.
template <>
struct std::hash<hglrt::error> {
    std::size_t operator()(const hglrt::error& value) const { return hglrt::hash_of(value); }
};

// The SDK owns "hgl.error" for CanonicalError. Give the located
// scalar its own name, including when packed into a bundle (CAP-6).
template <>
struct hgraph::static_schema_detail::scalar_name<hglrt::error> {
    static constexpr std::string_view value{"hgl.error_with_place"};
};

template <>
struct hgraph::scalar_descriptor<hglrt::error> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return TypeRegistry::instance().register_scalar<hglrt::error>(
            static_schema_detail::scalar_name<hglrt::error>::value);
    }
};

template <>
struct std::hash<hglrt::Caller> {
    std::size_t operator()(const hglrt::Caller&) const { return 0; }
};

template <>
struct hgraph::scalar_descriptor<hglrt::Caller> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return hglrt::detail::named_scalar_meta<hglrt::Caller>([] { return std::string{"hgl.caller"}; });
    }
};

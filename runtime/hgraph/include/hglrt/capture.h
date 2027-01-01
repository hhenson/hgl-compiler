// ERR-7, ERR-8: the boundary supplies canonical errors and preserves writes
// made before failure. Its child lifetime is shorter than the boundary's.
// The first part has a host of its own, and a second host holds the switch that
// selects a fresh one. Their parent holds both outputs. Each capture owns its
// selector, including in a map or another capture.
// TIME-2: both hosts depend on the arguments and on no step of the library's, so
// a part runs at the rank of its host, the first one and each that follows.
#pragma once

#include <hglrt/calls.h>

#include <hglrt/boundary.h>
#include <hglrt/endpoints.h>
#include <hglrt/failure.h>
#include <hglrt/key_sets.h>
#include <hglrt/value_text.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <cstddef>
#include <expected>
#include <functional>
#include <optional>
#include <span>
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

/// What a capture of a call whose output is of the hgraph schema `S` gives:
/// `.value`, the call's own output, and `.error`, a connection of `error`
/// (ERR-7), as hgraph's `try_except_` names them.
template <class S, class E = error>
using captured = hgraph::UnNamedTSB<hgraph::Field<"value", S>, hgraph::Field<"error", hgraph::TS<E>>>;

/// The SDK hosts publish canonical errors. The public boundary adds
/// the place of the captured operation before publishing HGL's error.
inline constexpr hgraph::ErrorCaptureOptions capture_options{.canonical_errors = true};

namespace detail {
/// The port of the field `index` of the capture `boundary`, which is a node's
/// output: the node, and the field's position after the output's own path.
template <class Field, class S, class E>
hgraph::Port<Field> captured_field(const hgraph::Port<captured<S, E>>& boundary, std::size_t index) {
    std::vector<std::size_t> path = boundary.path();
    path.push_back(index);
    return hgraph::Port<Field>{boundary.checked_wiring(), boundary.node(), std::move(path)};
}
} // namespace detail

/// `seen.value` of the capture `boundary` (ERR-7: "`.value` retains the
/// normal output type"): what the call publishes, as it publishes it. "A
/// result the callable returns as data, an Err included, is its `.value`
/// and no failure."
template <class S>
hgraph::Port<S> captured_value(const hgraph::Port<captured<S>>& boundary) {
    if constexpr (detail::holds_abstract<S>) {
        return field_port<0>(boundary);
    } else {
        return detail::captured_field<S>(boundary, 0);
    }
}

/// `seen.error` of the capture `boundary` (ERR-7): a connection of `error`,
/// which ticks with each failure of an evaluation the boundary covers.
template <class S>
hgraph::Port<hgraph::TS<error>> captured_error(const hgraph::Port<captured<S>>& boundary) {
    if constexpr (detail::holds_abstract<S>) {
        return field_port<1>(boundary);
    } else {
        return detail::captured_field<hgraph::TS<error>>(boundary, 1);
    }
}

/// `seen.error` of a capture of a call with no result, whose boundary is the
/// connection of `error` itself.
inline hgraph::Port<hgraph::TS<error>> captured_error(const hgraph::Port<hgraph::TS<error>>& boundary) {
    return boundary;
}

namespace detail {
using CaptureKey = hgraph::TS<i64>;

/// ERR-8, TIME-2: the selector owns the current attempt, separately for each
/// activation. It takes no input. Wire it before the hosts that read it, as it
/// has to start before them.
hgraph::Port<CaptureKey> capture_attempt(hgraph::Wiring& wiring);

/// ERR-8.3: chooses the part that the switch in the restart host runs: another
/// at each of `ticks` after the one of `attempt` ended.
hgraph::Port<CaptureKey> capture_key(hgraph::Wiring& wiring, const hgraph::Port<CaptureKey>& attempt,
                                     const hgraph::Port<CaptureKey>& ticks);

/// A node that holds the child `graph`, given `inputs`: the selector, which adds
/// nothing to its rank (TIME-2), and then the arguments. ERR-8.6: identical calls
/// own separate lifetimes, so no two share one.
hgraph::WiringPortRef capture_host_node(hgraph::Wiring& wiring, const char* name, hgraph::CompiledSubGraph graph,
                                        std::vector<hgraph::WiringPortRef> inputs);

/// ERR-1, ERR-8: hgraph's `compiled::try_except_` of `part`, with canonical
/// errors, which takes failures alone: an exception of the host passes it.
hgraph::WiringPortRef capture_boundary(hgraph::Wiring& wiring, std::span<const hgraph::WiringPortRef> inputs,
                                       hgraph::CompiledSubGraph part);

/// TIME-10, ERR-8.5: a reference reader takes the returned designation.
/// An ordinary reader can still be observing the previous attempt's endpoint.
struct CaptureReferencePorts {
    hgraph::WiringPortRef designation;
    hgraph::WiringPortRef observed;
};

/// ERR-8 item 5: store both results outside the switch.
hgraph::WiringPortRef capture_result(hgraph::Wiring& wiring, hgraph::WiringPortRef initial,
                                     hgraph::WiringPortRef branch, const hgraph::Port<CaptureKey>& key,
                                     const hgraph::WiringPortRef* moved,
                                     const hgraph::TSValueTypeMetaData* output,
                                     const CaptureReferencePorts* references);

/// The host of the first part, and the one of those that follow.
const hgraph::WiringInstance* capture_host(const hgraph::WiringInstance* result, bool successor = false);

/// END-10: only a publication ticks. A valid empty designation is a
/// publication too, while a withdrawal is not.
template <class S>
struct CaptureTick {
    static constexpr auto name = "hgl.capture_tick";
    static void eval(hgraph::In<"previous", CaptureKey, hgraph::InputValidity::Unchecked> previous,
                     hgraph::In<"input", S, hgraph::InputValidity::Unchecked> input,
                     hgraph::Out<CaptureKey> out) {
        if (crossing_modified<S>(input) || fn_modified(previous)) {
            out.set(i64{1});
        }
    }
};

/// RUN-4, SVC-4: collect the feeds the part reads while it is composed for
/// its first host. The restart host watches them, and so does that of each
/// enclosing capture, including ones a member of a map reads.
struct CaptureWiring {
    using Pulse = hgraph::Port<CaptureKey>;
    using Watch = std::function<Pulse(hgraph::Wiring&, Pulse)>;
    inline static thread_local CaptureWiring* current = nullptr;
    CaptureWiring* outer = std::exchange(current, this);
    std::vector<Watch> watches;
    std::optional<hgraph::CompiledSubGraph> part;
    // ERR-8.4: whether a tick starts another part.
    bool restart;

    explicit CaptureWiring(bool restart) : restart(restart) {}
    CaptureWiring(const CaptureWiring&) = delete;
    CaptureWiring& operator=(const CaptureWiring&) = delete;
    ~CaptureWiring() { current = outer; }
};

// ERR-7, FN-16, TIME-10: `.value` is an output of the boundary's own, which
// takes the samples of a selection (CTRL-13). After failure it follows an
// outside endpoint through the held reference until a successor supplies a
// value (ERR-8.5). Where the call may return a designation, and not only
// that of an ordinary argument, a node beside it publishes that one. A `ref`
// input given `.value` takes it from there (`designated`), and an ordinary input
// reads the output.

/// The name of the node that publishes the designation a captured call returns.
inline constexpr const char* capture_designation_name = "hgl.capture_designation";

/// The captured part's `reader` starts: it gives the designation of this attempt.
void returns_designation(const hgraph::NodeView& reader, hgraph::DateTime now);

/// What the captured part's `reader` found the call to return: a reference, or
/// none. An attempt that has returned none yet leaves the one before it (ERR-8).
void return_designation(const hgraph::NodeView& reader, std::optional<hgraph::TimeSeriesReference> found,
                        hgraph::DateTime now);

/// The parent's `holder` of the designation starts.
void holds_designation(const hgraph::NodeView& holder, hgraph::DateTime now);

/// The designation for the parent's `holder` to publish, or none.
const std::optional<hgraph::TimeSeriesReference>& held_designation(const hgraph::NodeView& holder,
                                                                   hgraph::DateTime now);

/// How many parts the capture started after its first, whose selector is the
/// first input of `reader`.
i64 attempt_number(const hgraph::NodeView& reader, hgraph::DateTime now);

/// EXPR-7, FN-16: while a captured part is composed, the values it has a
/// designation of apart, each with that one. A part of such a value is then
/// designated through the same part of the designation (`designated`).
struct CrossedArguments {
    inline static thread_local CrossedArguments* current = nullptr;
    CrossedArguments* outer = std::exchange(current, this);
    std::vector<std::pair<hgraph::WiringPortRef, hgraph::WiringPortRef>> values;

    CrossedArguments() = default;
    CrossedArguments(const CrossedArguments&) = delete;
    CrossedArguments& operator=(const CrossedArguments&) = delete;
    ~CrossedArguments() { current = outer; }
};

/// FN-16, TIME-10: the designation of an input that a graph takes on one port
/// with its value, from a node of the graph's own.
template <class S>
struct CrossedDesignation {
    static constexpr auto name = "hgl.crossed_designation";
    static constexpr bool schedule_on_start = true;

    static void eval(hgraph::In<"target", hgraph::REF<S>, hgraph::InputValidity::Unchecked> target,
                     hgraph::Out<hgraph::REF<S>> out) {
        follow_designation(target, out);
    }
};

/// ERR-8, FN-16: whether `port`, an argument that a captured call may give back,
/// is a reference, which `.value` then gives on: a `ref` result, an element
/// selected at a live index or key, the result of a selection, or the `.value` of
/// a capture that gives one. An ordinary connection is none. That is also the
/// answer for the input of a branch or a `map`'s child, where it is not known.
bool designates_reference(hgraph::Wiring& wiring, const hgraph::WiringPortRef& port);

/// Reads what the captured call returns, inside the part.
template <class S>
struct ReturnedDesignation {
    static constexpr auto name = "hgl.returned_designation";
    static constexpr bool schedule_on_start = true;

    static void start(hgraph::NodeView node, hgraph::DateTime now) { returns_designation(node, now); }

    static void eval(hgraph::In<"target", hgraph::REF<S>, hgraph::InputValidity::Unchecked> target,
                     hgraph::NodeView node, hgraph::DateTime now) {
        std::optional<hgraph::TimeSeriesReference> found;
        if (target.valid()) {
            found = target.value();
        }
        return_designation(node, std::move(found), now);
    }
};

/// Publishes the designation in the graph around the capture. It outlives each
/// attempt. The inputs only rank it after the hosts that write to it.
template <class S>
struct HeldDesignation {
    static constexpr auto name = capture_designation_name;

    static void start(hgraph::NodeView node, hgraph::DateTime now) { holds_designation(node, now); }

    static void eval(hgraph::In<"key", CaptureKey, hgraph::InputActivity::Passive, hgraph::InputValidity::Unchecked>,
                     hgraph::In<"initial", hgraph::TS<hgraph::CanonicalError>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>,
                     hgraph::In<"branch", hgraph::TS<hgraph::CanonicalError>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>,
                     hgraph::NodeView node, hgraph::DateTime now, hgraph::Out<hgraph::REF<S>> out) {
        if (const auto& held = held_designation(node, now)) {
            out.set(*held);
        } else if (out.valid()) {
            fn_invalidate(out);
        }
    }
};

/// ERR-8.5, CTRL-13: a new part can designate an endpoint before it
/// holds a value. Keep the old observation until the first value arrives,
/// then follow every change of designation in this attempt (TIME-10).
template <class S>
struct ObservedDesignation {
    static constexpr auto name = "hgl.observed_designation";

    /// The last part that held a value, as `attempt_number` counts them.
    static void start(hgraph::State<i64> followed) { followed.set(i64{0}); }

    static void eval(hgraph::In<"key", CaptureKey, hgraph::InputActivity::Passive, hgraph::InputValidity::Unchecked>,
                     hgraph::In<"target", hgraph::REF<S>, hgraph::InputValidity::Unchecked> target,
                     hgraph::In<"successor", S, hgraph::InputValidity::Unchecked> successor,
                     hgraph::State<i64> followed, hgraph::NodeView node, hgraph::DateTime now,
                     hgraph::Out<hgraph::REF<S>> out) {
        const i64 attempt = attempt_number(node, now);
        if (attempt != followed.get()) {
            if (!successor.valid()) {
                return;
            }
            followed.set(attempt);
        }
        follow_designation(target, out);
    }
};

/// Register the child that the boundary actually starts. Only this graph
/// stops on failure. The enclosing branch can still publish both fields.
struct CapturePart {
    static constexpr auto name = "hgl.capture_part";
    static void start(hgraph::NodeView node, hgraph::DateTime now);
    static void eval(hgraph::DateTime) {}
};

struct EndCapture {
    static constexpr auto name = "hgl.end_capture";
    static void eval(hgraph::In<"failure", hgraph::TS<hgraph::CanonicalError>> failure, hgraph::NodeView node,
                     hgraph::DateTime now);
};

// TIME-10, FN-16: the switch can bind a REF to its input slot even
// while the caller designates nothing. Carry the actual designation as
// data through both child boundaries, just as a split map input does.
using CaptureReference = hgraph::TS<hgraph::TimeSeriesReference>;

template <class S>
struct ReadDesignation {
    static constexpr auto name = "hgl.capture_designation";
    static constexpr bool schedule_on_start = true;

    static void eval(hgraph::In<"target", hgraph::REF<S>, hgraph::InputValidity::Unchecked> target,
                     hgraph::Out<CaptureReference> out) {
        // TIME-10: retain validity separately from the designation.
        if (target.valid()) {
            out.set(target.value());
        } else if (out.valid()) {
            fn_invalidate(out);
        }
    }
};

template <class P>
struct CaptureArgument {
    using Type = P;

    template <class A>
    static const A& outside(hgraph::Wiring&, const A& input) {
        return input;
    }

    /// `input` of a host, as its boundary gives it to the part.
    static decltype(auto) cross(hgraph::Wiring&, P& input) {
        return std::forward<P>(input);
    }

    static decltype(auto) inside(hgraph::Wiring&, P& input) {
        return std::forward<P>(input);
    }
};

template <class S>
struct CaptureArgument<hgraph::Port<hgraph::REF<S>>> {
    using Type = hgraph::Port<CaptureReference>;

    template <class A>
    static Type outside(hgraph::Wiring& wiring, const hgraph::Port<A>& input) {
        return ::hglrt::shared_node<ReadDesignation<S>>(wiring, designated(wiring, input));
    }

    static Type cross(hgraph::Wiring& wiring, const hgraph::Port<hgraph::REF<S>>& input) {
        return outside(wiring, input);
    }

    static auto inside(hgraph::Wiring& wiring, const Type& input) {
        return ::hglrt::shared_node<key_sets_detail::SplitReference<S, true>>(wiring, input);
    }
};

template <class G, class Signature = decltype(&G::compose)>
struct CaptureBranches;

template <class G, class R, class... P>
struct CaptureBranches<G, R (*)(hgraph::Wiring&, P...)> {
    struct Part : named<G> {
        static R compose(hgraph::Wiring& wiring, typename CaptureArgument<P>::Type... parameters) {
            hgraph::wire<CapturePart>(wiring);
            CrossedArguments crossed;
            if constexpr (std::is_void_v<R>) {
                G::compose(wiring, CaptureArgument<P>::inside(wiring, parameters)...);
            } else {
                auto result = G::compose(wiring, CaptureArgument<P>::inside(wiring, parameters)...);
                // A list of boundary inputs has no single output for the
                // enclosing switch to follow. Give it a local writer (EXPR-9).
                if constexpr (list_schema<typename R::schema>::value) {
                    if (result.erased().is_structural_source() ||
                        (!result.erased().is_null_source() && !result.node())) {
                        return selected_child_result(wiring, result);
                    }
                }
                return result;
            }
        }
    };

    struct Live {
        // The host of a child graph takes a C string. The captured Part
        // keeps G's own name, which may be a std::string (ERR-4).
        static constexpr auto name = "hgl.capture_live";

        static auto compose(hgraph::Wiring& wiring, typename CaptureArgument<P>::Type... parameters) {
            // RUN-4: both wrappers bind their own ports to a single
            // compilation of the call, including service composition.
            auto& part = CaptureWiring::current->part;
            if (!part) {
                part.emplace(compile_shaped_child<Part>(wiring, parameters...).graph);
            }
            std::vector<hgraph::WiringPortRef> inputs;
            ([&] {
                if constexpr (is_port<std::remove_cvref_t<decltype(parameters)>>) {
                    inputs.push_back(parameters.erased());
                }
            }(), ...);
            const hgraph::Port<void> boundary{
                wiring, capture_boundary(wiring, inputs, hgraph::CompiledSubGraph{*part})};
            if constexpr (std::is_void_v<R>) {
                auto failure = boundary.template as<hgraph::TS<hgraph::CanonicalError>>();
                hgraph::wire<EndCapture>(wiring, failure);
                return failure;
            } else {
                auto result = boundary.template as<captured<typename R::schema, hgraph::CanonicalError>>();
                hgraph::wire<EndCapture>(wiring, captured_field<hgraph::TS<hgraph::CanonicalError>>(result, 1));
                return result;
            }
        }
    };

    using Result = typename hgraph::StaticGraphSignature<Live>::output_type;

    // ERR-4: only the two SDK hosts use the canonical error schema.
    static auto published_schema() {
        if constexpr (std::is_void_v<R>) {
            return std::type_identity<hgraph::TS<error>>{};
        } else {
            return std::type_identity<captured<typename R::schema>>{};
        }
    }

    /// The host of the first part. TIME-2: a designation is read in the host, so
    /// that reading it is no step before it.
    struct Initial {
        static constexpr auto name = Live::name;

        static Result compose(hgraph::Wiring& wiring, hgraph::Port<CaptureKey>, P... arguments) {
            return Live::compose(wiring, CaptureArgument<P>::cross(wiring, arguments)...);
        }
    };

    struct Ended {
        static Result compose(hgraph::Wiring& wiring, typename CaptureArgument<P>::Type...) {
            return never<typename Result::schema>(wiring);
        }
    };

    template <class... Args>
    static auto inputs(hgraph::Wiring& wiring, const Args&... args) {
        // Keep configurations by reference and own any newly wired ports.
        return std::tuple<decltype(CaptureArgument<P>::outside(wiring, args))...>{
            CaptureArgument<P>::outside(wiring, args)...};
    }

    /// ERR-8.3: what of an argument restarts the part.
    enum class Watched {
        /// Nothing: a configuration, or the designation beside an ordinary
        /// argument, which is only how it crosses.
        nothing,
        /// A tick of the input that the part takes.
        input,
        /// A tick of its value, where only the part's transport is a reference.
        value
    };

    template <std::size_t I, class Parameter>
    static consteval Watched watched() {
        if constexpr (is_port<Parameter>) {
            if constexpr (requires { G::capture_ignores(I); }) {
                if (G::capture_ignores(I)) {
                    return Watched::nothing;
                }
            }
            if constexpr (referenced<typename Parameter::schema>::value &&
                          requires { G::capture_watches_value(I); }) {
                if (G::capture_watches_value(I)) {
                    return Watched::value;
                }
            }
            return Watched::input;
        } else {
            return Watched::nothing;
        }
    }

    /// The port of the value of the argument `I`, where its ticks restart the
    /// part, and none otherwise.
    template <std::size_t I, class P0, class Arg>
    static auto watched_value([[maybe_unused]] hgraph::Wiring& wiring, [[maybe_unused]] const Arg& arg) {
        using Parameter = std::remove_cvref_t<P0>;
        if constexpr (watched<I, Parameter>() == Watched::value) {
            using S = typename referenced<typename Parameter::schema>::type;
            return std::tuple<hgraph::Port<S>>{
                hgraph::Port<S>{wiring, hgraph::graph_wiring_detail::adapt_source_for_input(
                                            wiring, hgraph::schema_descriptor<S>::ts_meta(), arg.erased())}};
        } else {
            return std::tuple<>{};
        }
    }

    template <class... Args>
    static auto watched_values(hgraph::Wiring& wiring, const Args&... args) {
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return std::tuple_cat(watched_value<I, P>(wiring, args)...);
        }(std::index_sequence_for<P...>{});
    }

    template <class S>
    static void watch(hgraph::Wiring& wiring, hgraph::Port<CaptureKey>& pulse, const hgraph::Port<S>& input) {
        pulse = hgraph::wire<CaptureTick<S>>(wiring, pulse, input);
    }

    template <std::size_t I, class P0>
    static void watch_input([[maybe_unused]] hgraph::Wiring& wiring,
                            [[maybe_unused]] hgraph::Port<CaptureKey>& pulse,
                            [[maybe_unused]] const P0& argument) {
        if constexpr (watched<I, std::remove_cvref_t<P0>>() == Watched::input) {
            watch(wiring, pulse, argument);
        }
    }

    /// TIME-2, ERR-8: the host of each part after the first. What watches the
    /// arguments, and the choice of a part, have ranks in this host alone, so a
    /// new part runs at the rank of the first one. `Values` are the ports of
    /// `watched_values`.
    template <class Values>
    struct Restarted;

    template <class... V>
    struct Restarted<std::tuple<V...>> {
        static constexpr auto name = "hgl.capture_restart";

        static Result compose(hgraph::Wiring& wiring, hgraph::Port<CaptureKey> attempt, V... values,
                              P... arguments) {
            auto pulse = never<CaptureKey>(wiring);
            if (CaptureWiring::current->restart) {
                [&]<std::size_t... I>(std::index_sequence<I...>) {
                    (watch_input<I>(wiring, pulse, arguments), ...);
                }(std::index_sequence_for<P...>{});
                (watch(wiring, pulse, values), ...);
                for (const auto& feed : CaptureWiring::current->watches) {
                    pulse = feed(wiring, pulse);
                }
            }
            const auto key = capture_key(wiring, attempt, pulse);
            return std::apply([&](const auto&... ports) {
                auto live = compile_shaped_child<Live>(wiring, ports...);
                auto ended = compile_shaped_child<Ended>(wiring, ports...);
                std::vector<hgraph::SwitchBranchGraph> branches;
                // Distinct keys that select the same fallback can keep the same SDK
                // branch. Give each live key its own branch using the same compiled call.
                branches.push_back({hgraph::Value{i64{1}}, live.graph});
                branches.push_back({hgraph::Value{i64{2}}, std::move(live.graph)});
                hgraph::SwitchBranchGraph inactive{{}, std::move(ended.graph)};
                return Result{wiring, hgraph::compiled::switch_(wiring, key.erased(), live.inputs,
                                                                std::move(branches), std::move(inactive))};
            }, inputs(wiring, arguments...));
        }
    };

    /// ERR-8, FN-16: whether the call may give a reference to hold beside its
    /// value: one it makes, or an argument it passes on that is one.
    template <class... Args>
    static bool gives_reference(hgraph::Wiring& wiring, const Args&... args) {
        if constexpr (requires { G::passes_designation(std::size_t{0}); }) {
            std::size_t index = 0;
            bool found = false;
            ([&] {
                if constexpr (is_port<Args>) {
                    found = found || (G::passes_designation(index) && designates_reference(wiring, args.erased()));
                }
                ++index;
            }(), ...);
            return found;
        } else {
            return true;
        }
    }
};
} // namespace detail

/// CTRL-13, EXPR-7, FN-16: one port of both routes of a connection, for a graph
/// that gives a parameter to an ordinary reader and to a `ref` input. It has the
/// ticks of `value`. While this is in scope, `designated` finds the designation
/// `reference` through the port, also where the graph passes it further on.
template <class S>
class CrossedPort {
  public:
    CrossedPort(hgraph::Wiring& wiring, const hgraph::Port<S>& value, const hgraph::Port<S>& reference)
        : port_(selected_child_result(wiring, value)) {
        const hgraph::Port<S> designation =
            hgraph::wire<detail::CrossedDesignation<S>>(wiring, designated(wiring, reference)).template as<S>();
        scope_.values.emplace_back(port_.erased(), designation.erased());
    }

    [[nodiscard]] const hgraph::Port<S>& port() const { return port_; }

  private:
    detail::CrossedArguments scope_;
    hgraph::Port<S> port_;
};

/// The argument a captured call returns a part of, or one through a selection
/// (EXPR-7, FN-16), which no form of the call takes on both routes. With ticks
/// of its `own` (`has_own_ticks`, CTRL-13) it is the value, by a node of the
/// part's, from which `designated` finds the designation. Otherwise what the
/// designation gives is the value too.
template <class S>
hgraph::Port<S> captured_argument(hgraph::Wiring& wiring, const hgraph::Port<S>& value,
                                  const hgraph::Port<hgraph::REF<S>>& designation, bool own) {
    const hgraph::Port<S> reference = designation.template as<S>();
    if (!own) {
        return reference;
    }
    const hgraph::Port<S> crossed = selected_child_result(wiring, value);
    if (auto* scope = detail::CrossedArguments::current) {
        scope->values.emplace_back(crossed.erased(), reference.erased());
    }
    return crossed;
}

/// ERR-7, FN-16: `value`, the result of a captured call, which may carry a
/// designation: that of `reference`, where the call gives it apart (EXPR-7).
template <class S>
hgraph::Port<S> designating(hgraph::Wiring& wiring, hgraph::Port<S> value, const hgraph::Port<S>& reference) {
    hgraph::wire<detail::ReturnedDesignation<S>>(wiring, designated(wiring, reference));
    return value;
}
template <class S>
hgraph::Port<S> designating(hgraph::Wiring& wiring, hgraph::Port<S> value) {
    return designating<S>(wiring, value, value);
}

/// ERR-8, RUN-4: compose the call once, for a host of its first part and for a
/// host that alternates between two live branches, so a tick immediately following
/// a failure selects afresh.
template <class G, class... Args>
auto capture_with_restart(hgraph::Wiring& wiring, bool restart, const Args&... args) {
    using Branches = detail::CaptureBranches<G>;
    using Result = typename Branches::Result;
    const auto key = detail::capture_attempt(wiring);
    const auto host = [&]<class Host>(std::type_identity<Host>, const auto&... given) {
        auto child = compile_shaped_child<Host>(wiring, key, given...);
        return detail::capture_host_node(wiring, Host::name, std::move(child.graph), std::move(child.inputs));
    };
    const auto values = Branches::watched_values(wiring, args...);
    detail::CaptureWiring scope{restart};
    // CRUN-1: the first part belongs to the parent lifecycle, including
    // when a stop or an upstream failure prevents any evaluation.
    auto initial = host(std::type_identity<typename Branches::Initial>{}, args...);
    auto branch = std::apply([&](const auto&... ports) {
        using Restarted = typename Branches::template Restarted<std::tuple<std::remove_cvref_t<decltype(ports)>...>>;
        return host(std::type_identity<Restarted>{}, ports..., args...);
    }, values);
    std::optional<detail::CaptureReferencePorts> references;
    if constexpr (requires { G::returns_designation; }) {
        using Value = typename detail::field_of<0, typename Result::schema>::schema;
        // ERR-4: the hosts publish the canonical error of the SDK.
        using HostError = hgraph::TS<hgraph::CanonicalError>;
        if (Branches::gives_reference(wiring, args...)) {
            const auto designation = hgraph::wire<detail::HeldDesignation<Value>>(
                wiring, key, detail::captured_field<HostError>(Result{wiring, initial}, 1),
                detail::captured_field<HostError>(Result{wiring, branch}, 1));
            const auto observed = hgraph::wire<detail::ObservedDesignation<Value>>(
                wiring, key, designation, detail::captured_field<Value>(Result{wiring, branch}, 0));
            references.emplace(detail::CaptureReferencePorts{designation.erased(), observed.erased()});
        }
    }
    const auto* routes = references ? &*references : nullptr;
    using Published = typename decltype(Branches::published_schema())::type;
    const auto* output = hgraph::schema_descriptor<Published>::ts_meta();
    using Keys = key_ticks::KeyTicks<typename Result::schema>;
    if constexpr (Keys::any) {
        std::vector<hgraph::Port<void>> changes{
            Keys::of(wiring, Result{wiring, initial}), Keys::of(wiring, Result{wiring, branch})};
        // SET-1, MAP-10: a silent key can change after both hosts stop.
        if (routes) {
            using Value = typename detail::field_of<0, typename Result::schema>::schema;
            const hgraph::Port<hgraph::REF<Value>> observed{wiring, routes->observed};
            changes.push_back(key_ticks::KeyTicks<Value>::of(wiring, observed.template as<Value>()));
        }
        const auto moved = key_ticks::all_key_ticks(wiring, changes).erased();
        return hgraph::Port<Published>{
            wiring, detail::capture_result(wiring, std::move(initial), std::move(branch), key, &moved, output,
                                          routes)};
    } else {
        return hgraph::Port<Published>{
            wiring, detail::capture_result(wiring, std::move(initial), std::move(branch), key, nullptr, output,
                                          routes)};
    }
}

/// ERR-7: a capture with the default restart policy.
template <class G, class... Args>
auto capture(hgraph::Wiring& wiring, const Args&... args) {
    return capture_with_restart<G>(wiring, true, args...);
}

namespace detail {
/// ERR-7: leave configurations and ordinary ports in their usual slots.
template <class P>
struct CaptureSlot {
    using Type = P;
    template <class A>
    const A& send(hgraph::Wiring&, const A& value) const { return value; }
    template <class A>
    decltype(auto) receive(hgraph::Wiring&, A&& value) const { return std::forward<A>(value); }
};

template <crosses_given S>
struct CaptureSlot<hgraph::Port<S>> : Crossing<S> {
    using Type = hgraph::Port<CrossingSlot<S>>;
};

/// TIME-9a.1, ERR-8.3: both hosts take the same typed slots. The schema
/// of each is wiring data, scoped to this composition even for recursion.
template <class G, class Signature = decltype(&G::compose)>
struct GivenCapture;

/// FN-16: an unchanged result slot still returns the original designation.
/// A delivery slot is an internal sample, never a reference to that sample.
template <class G, class R>
struct CaptureRoutes : named<G> {};

template <class G, class R>
    requires (std::is_same_v<typename CaptureSlot<R>::Type, R> && requires { G::returns_designation; })
struct CaptureRoutes<G, R> : named<G> {
    static constexpr bool returns_designation = G::returns_designation;
    static constexpr bool passes_designation(std::size_t index)
        requires requires { G::passes_designation(index); }
    {
        return G::passes_designation(index);
    }
};

template <class G, class R, class... P>
struct GivenCapture<G, R (*)(hgraph::Wiring&, P...)> : CaptureRoutes<G, R> {
    inline static thread_local GivenCapture* current = nullptr;
    GivenCapture* outer = std::exchange(current, this);
    std::tuple<CaptureSlot<P>...> inputs;
    CaptureSlot<R> output;
    ~GivenCapture() { current = outer; }

    static constexpr bool capture_ignores(std::size_t index) {
        if constexpr (requires { G::capture_ignores(index); }) {
            return G::capture_ignores(index);
        }
        return false;
    }

    static constexpr bool capture_watches_value(std::size_t index) {
        if constexpr (requires { G::capture_watches_value(index); }) {
            return G::capture_watches_value(index);
        }
        return false;
    }

    static typename CaptureSlot<R>::Type compose(hgraph::Wiring& wiring, typename CaptureSlot<P>::Type... values) {
        auto& frame = *current;
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            if constexpr (std::is_void_v<R>) {
                G::compose(wiring, std::get<I>(frame.inputs).receive(wiring, values)...);
            } else {
                auto port = G::compose(wiring, std::get<I>(frame.inputs).receive(wiring, values)...);
                return frame.output.send(wiring, port);
            }
        }(std::index_sequence_for<P...>{});
    }

    template <class... A>
    auto wire(hgraph::Wiring& wiring, bool restart, const A&... args) {
        // FN-16: a forwarded argument may designate another endpoint.
        // Decoding its samples would make a saved reference follow the copy.
        if constexpr (!std::is_same_v<typename CaptureSlot<R>::Type, R> && requires { G::returns_designation; }) {
            if (CaptureBranches<G>::gives_reference(wiring, args...)) {
                fail_uncoded("capture of a reference to a plain abstract struct is not written yet",
                             std::source_location::current());
            }
        }
        auto result = [&]<std::size_t... I>(std::index_sequence<I...>) {
            return capture_with_restart<GivenCapture>(wiring, restart, std::get<I>(inputs).send(wiring, args)...);
        }(std::index_sequence_for<P...>{});
        if constexpr (!std::is_same_v<typename CaptureSlot<R>::Type, R>) {
            using Boundary = captured<typename R::schema>;
            const auto value = output.receive(wiring, captured_value(result));
            return hgraph::Port<Boundary>{wiring, structural_given(hgraph::schema_descriptor<Boundary>::ts_meta(),
                                                                    {value.given(), captured_error(result).erased()})};
        } else {
            return result;
        }
    }
};
} // namespace detail

/// ERR-7: the boundary of a graph that takes or gives a plain abstract struct, or
/// the nullable of one.
template <class G, class... A>
auto given_capture(hgraph::Wiring& wiring, bool restart, const A&... args) {
    detail::GivenCapture<G> frame;
    return frame.wire(wiring, restart, args...);
}

} // namespace hglrt

/// A result (ERR-2: "Temporal outcomes publish atomically, including
/// repeats") is registered with hgraph as an atomic, under `hgl.` and its
/// HGL type's name, the first time hgraph asks for its schema: hgraph holds
/// it whole and compares it with its own equality, which compares the tag,
/// then the payload. The error scalar is registered in failure.h.
template <class V, class E>
struct hgraph::scalar_descriptor<std::expected<V, E>> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return hglrt::detail::named_scalar_meta<std::expected<V, E>>();
    }
};

// ERR-7, ERR-8: try_except_ supplies canonical errors and preserves writes
// made before failure. Its child lifetime is shorter than the boundary's.
// A switch selects a fresh attempt. Its parent holds both outputs.
// Each switch owns its selector, including in a map or another capture.
#pragma once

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
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

/// What a capture of a call whose output is of the hgraph schema `S` gives:
/// `.value`, the call's own output, and `.error`, a connection of `error`
/// (ERR-7), as hgraph's `try_except_` names them.
template <class S>
using captured = hgraph::UnNamedTSB<hgraph::Field<"value", S>, hgraph::Field<"error", hgraph::TS<error>>>;

/// How every capture asks hgraph to capture: with canonical errors, so that
/// what the boundary publishes is HGL's `error` (ERR-4), and not hgraph's
/// `NodeError`.
inline constexpr hgraph::ErrorCaptureOptions capture_options{.canonical_errors = true};

namespace detail {
/// The port of the field `index` of the capture `boundary`, which is a node's
/// output: the node, and the field's position after the output's own path.
template <class Field, class S>
hgraph::Port<Field> captured_field(const hgraph::Port<captured<S>>& boundary, std::size_t index) {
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
    return detail::captured_field<S>(boundary, 0);
}

/// `seen.value` of a capture of a call that returns a designation (ERR-7,
/// FN-16): a connection of what it designates. A `ref` reader takes the
/// designation the call returned, and an ordinary one follows it (TIME-10).
template <class S>
hgraph::Port<S> captured_value(const hgraph::Port<captured<hgraph::REF<S>>>& boundary) {
    return detail::captured_field<hgraph::REF<S>>(boundary, 0).template as<S>();
}

/// `seen.error` of the capture `boundary` (ERR-7): a connection of `error`,
/// which ticks with each failure of an evaluation the boundary covers.
template <class S>
hgraph::Port<hgraph::TS<error>> captured_error(const hgraph::Port<captured<S>>& boundary) {
    return detail::captured_field<hgraph::TS<error>>(boundary, 1);
}

/// `seen.error` of a capture of a call with no result, whose boundary is the
/// connection of `error` itself.
inline hgraph::Port<hgraph::TS<error>> captured_error(const hgraph::Port<hgraph::TS<error>>& boundary) {
    return boundary;
}

namespace detail {
using CaptureKey = hgraph::TS<i64>;

/// ERR-8: the selector owns the current attempt, separately for each activation.
hgraph::Port<CaptureKey> capture_key(hgraph::Wiring& wiring, const hgraph::Port<CaptureKey>& ticks);

/// ERR-8 item 5: store both results outside the switch.
hgraph::WiringPortRef capture_result(hgraph::Wiring& wiring, hgraph::WiringPortRef initial,
                                     hgraph::WiringPortRef branch, const hgraph::Port<CaptureKey>& key,
                                     const hgraph::WiringPortRef* moved);

/// The initial host, and the switch that owns subsequent attempts.
const hgraph::WiringInstance* capture_host(const hgraph::WiringInstance* result, bool successor = false);

/// END-10: only a publication ticks. A valid empty designation is a
/// publication too, while a withdrawal is not.
template <class S>
struct CaptureTick {
    static constexpr auto name = "hgl.capture_tick";
    static void eval(hgraph::In<"previous", CaptureKey, hgraph::InputValidity::Unchecked> previous,
                     hgraph::In<"input", S, hgraph::InputValidity::Unchecked> input,
                     hgraph::Out<CaptureKey> out) {
        if (fn_modified(input) || fn_modified(previous)) {
            out.set(i64{1});
        }
    }
};

/// RUN-4, SVC-4: collect the feeds the part reads while
/// composing the restart branch. Each enclosing capture also watches those
/// feeds, including ones named by deferred members.
struct CaptureWiring {
    using Pulse = hgraph::Port<CaptureKey>;
    using Watch = std::function<Pulse(hgraph::Wiring&, Pulse)>;
    inline static thread_local CaptureWiring* current = nullptr;
    CaptureWiring* outer = std::exchange(current, this);
    std::vector<Watch> watches;
    std::optional<hgraph::CompiledSubGraph> part;

    CaptureWiring() = default;
    CaptureWiring(const CaptureWiring&) = delete;
    CaptureWiring& operator=(const CaptureWiring&) = delete;
    ~CaptureWiring() { current = outer; }
};

/// Register the child that try_except_ actually starts. Only this graph
/// stops on failure. The enclosing branch can still publish both fields.
struct CapturePart {
    static constexpr auto name = "hgl.capture_part";
    static void start(hgraph::NodeView node, hgraph::DateTime now);
    static void eval(hgraph::DateTime) {}
};

struct EndCapture {
    static constexpr auto name = "hgl.end_capture";
    static void eval(hgraph::In<"failure", hgraph::TS<error>> failure, hgraph::NodeView node,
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

    static decltype(auto) inside(hgraph::Wiring&, P& input) {
        return std::forward<P>(input);
    }
};

template <class S>
struct CaptureArgument<hgraph::Port<hgraph::REF<S>>> {
    using Type = hgraph::Port<CaptureReference>;

    template <class A>
    static Type outside(hgraph::Wiring& wiring, const hgraph::Port<A>& input) {
        return hgraph::wire<ReadDesignation<S>>(wiring, designated(wiring, input));
    }

    static auto inside(hgraph::Wiring& wiring, const Type& input) {
        return hgraph::wire<key_sets_detail::SplitReference<S, true>>(wiring, input);
    }
};

template <class G, class Signature = decltype(&G::compose)>
struct CaptureBranches;

/// Whether the connection `source` may be a designation that moves (FN-16).
/// False for the ordinary output of a node in the graph being wired.
bool may_designate(const hgraph::WiringPortRef& source);

/// ERR-7, FN-16: whether some argument that the call `G` may return is given
/// a designation, so that `.value` has one to pass on.
template <class G, class... Args>
bool returns_designation(const Args&... args) {
    bool found = false;
    std::size_t index = 0;
    ([&] {
        if constexpr (is_port<Args>) {
            found = found || (G::capture_returns_argument(index) && may_designate(args.erased()));
        }
        ++index;
    }(), ...);
    return found;
}

/// The graph `G` of a call that returns only arguments with no designation. Its
/// result is a connection of the boundary's own, which keeps the last value
/// after the part has stopped (ERR-8), whatever the argument does then.
template <class G, class Signature = decltype(&G::compose)>
struct OrdinaryResult;

template <class G, class S, class... P>
struct OrdinaryResult<G, hgraph::Port<hgraph::REF<S>> (*)(hgraph::Wiring&, P...)> : named<G> {
    static constexpr bool capture_watches_value([[maybe_unused]] std::size_t index) {
        if constexpr (requires { G::capture_watches_value(index); }) {
            return G::capture_watches_value(index);
        } else {
            return false;
        }
    }

    static hgraph::Port<S> compose(hgraph::Wiring& wiring, P... parameters) {
        return G::compose(wiring, std::forward<P>(parameters)...).template as<S>();
    }
};

template <class G, class R, class... P>
struct CaptureBranches<G, R (*)(hgraph::Wiring&, P...)> {
    struct Part : named<G> {
        static R compose(hgraph::Wiring& wiring, typename CaptureArgument<P>::Type... parameters) {
            hgraph::wire<CapturePart>(wiring);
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
        // nested_ requires a C string for its host. The captured Part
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
                wiring, hgraph::compiled::try_except_(wiring, inputs, hgraph::CompiledSubGraph{*part}, capture_options)};
            if constexpr (std::is_void_v<R>) {
                auto failure = boundary.template as<hgraph::TS<error>>();
                hgraph::wire<EndCapture>(wiring, failure);
                return failure;
            } else {
                auto result = boundary.template as<captured<typename R::schema>>();
                hgraph::wire<EndCapture>(wiring, captured_error(result));
                return result;
            }
        }
    };

    using Result = typename hgraph::StaticGraphSignature<Live>::output_type;
    // ERR-8.6: identical calls still own separate lifetimes. Give nested_
    // the same unique selector input as switch_ so it cannot intern two
    // initial hosts together. The selector is not an argument of the call.
    struct Initial {
        static constexpr auto name = Live::name;

        static Result compose(hgraph::Wiring& wiring, hgraph::Port<CaptureKey>,
                              typename CaptureArgument<P>::Type... parameters) {
            return Live::compose(wiring, std::forward<typename CaptureArgument<P>::Type>(parameters)...);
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

    template <class S, class Arg>
    static auto watch(hgraph::Wiring& wiring, hgraph::Port<CaptureKey> pulse, const Arg& arg) {
        const auto input = hgraph::Port<S>{wiring, hgraph::graph_wiring_detail::adapt_source_for_input(
            wiring, hgraph::schema_descriptor<S>::ts_meta(), child_source<S>(wiring, arg))};
        return hgraph::wire<CaptureTick<S>>(wiring, pulse, input);
    }

    template <std::size_t I, class P0, class Arg>
    static void watch_argument(hgraph::Wiring& wiring, hgraph::Port<CaptureKey>& pulse, const Arg& arg) {
        using Parameter = std::remove_cvref_t<P0>;
        if constexpr (is_port<Parameter>) {
            using S = typename Parameter::schema;
            // ERR-8.3: follow value ticks when only the child's transport
            // uses a reference. Its compose still receives the designation.
            if constexpr (referenced<S>::value && requires { G::capture_watches_value(I); }) {
                if constexpr (G::capture_watches_value(I)) {
                    pulse = watch<typename referenced<S>::type>(wiring, pulse, arg);
                    return;
                }
            }
            pulse = watch<S>(wiring, pulse, arg);
        }
    }

    template <class... Args>
    static auto ticks(hgraph::Wiring& wiring, bool restart, const Args&... args) {
        auto pulse = never<CaptureKey>(wiring);
        if (restart) {
            [&]<std::size_t... I>(std::index_sequence<I...>) {
                (watch_argument<I, P>(wiring, pulse, args), ...);
            }(std::index_sequence_for<P...>{});
        }
        return pulse;
    }
};
} // namespace detail

/// ERR-8, RUN-4: compose the call once and alternate between two live
/// branches so a tick immediately following a failure selects afresh.
template <class G, class... Args>
auto capture_with_restart(hgraph::Wiring& wiring, bool restart, const Args&... args) {
    using Branches = detail::CaptureBranches<G>;
    using Result = typename Branches::Result;
    if constexpr (requires { G::capture_returns_argument(std::size_t{0}); }) {
        if (!detail::returns_designation<G>(args...)) {
            // `captured_value` gives a connection of what the call returns
            // from either boundary.
            auto port = capture_with_restart<detail::OrdinaryResult<G>>(wiring, restart, args...).erased();
            port.schema = hgraph::schema_descriptor<typename Result::schema>::ts_meta();
            return Result{wiring, std::move(port)};
        }
    }
    // CRUN-1: the first part belongs to the parent lifecycle, including
    // when a stop or an upstream failure prevents any selector evaluation.
    auto ticks = Branches::ticks(wiring, restart, args...);
    const auto inputs = Branches::inputs(wiring, args...);
    auto [live, initial, key] = std::apply([&](const auto&... ports) {
        detail::CaptureWiring scope;
        auto child = compile_shaped_child<typename Branches::Live>(wiring, ports...);
        if (restart) {
            for (const auto& watch : scope.watches) {
                ticks = watch(wiring, ticks);
            }
        }
        // TIME-2, ERR-8: EndCapture runs inside the fixed host. Find
        // hgraph::nested_ by argument-dependent lookup at instantiation.
        // Only units wiring captures include <hgraph/types/subgraph_wiring.h>.
        const auto selector = detail::capture_key(wiring, ticks);
        auto first = nested_<typename Branches::Initial>(wiring, selector, ports...);
        return std::tuple{std::move(child), first.erased(), selector};
    }, inputs);
    auto ended = std::apply([&](const auto&... ports) {
        return compile_shaped_child<typename Branches::Ended>(wiring, ports...);
    }, inputs);
    std::vector<hgraph::SwitchBranchGraph> branches;
    // Distinct keys that select the same fallback can keep the same SDK
    // branch. Give each live key its own branch using the same compiled call.
    branches.push_back({hgraph::Value{i64{1}}, live.graph});
    branches.push_back({hgraph::Value{i64{2}}, std::move(live.graph)});
    hgraph::SwitchBranchGraph inactive{{}, std::move(ended.graph)};
    auto branch = hgraph::compiled::switch_(wiring, key.erased(), live.inputs, std::move(branches),
                                            std::move(inactive));
    using Keys = key_ticks::KeyTicks<typename Result::schema>;
    if constexpr (Keys::any) {
        const auto moved = key_ticks::all_key_ticks(wiring, {
            Keys::of(wiring, Result{wiring, initial}), Keys::of(wiring, Result{wiring, branch})}).erased();
        return Result{wiring, detail::capture_result(wiring, std::move(initial), std::move(branch), key, &moved)};
    } else {
        return Result{wiring, detail::capture_result(wiring, std::move(initial), std::move(branch), key, nullptr)};
    }
}

/// FN-3: [`keep`] of a capture whose `.value` may be a designation. Reading
/// `.error` keeps the host, whichever output `.value` has.
template <class S>
hgraph::Port<captured<hgraph::REF<S>>> keep(hgraph::Wiring& wiring, hgraph::Port<captured<hgraph::REF<S>>> port) {
    hgraph::wire<detail::Keep<hgraph::TS<error>>>(wiring, captured_error(port));
    return port;
}

/// ERR-7: a capture with the default restart policy.
template <class G, class... Args>
auto capture(hgraph::Wiring& wiring, const Args&... args) {
    return capture_with_restart<G>(wiring, true, args...);
}

} // namespace hglrt

/// A result (ERR-2: "Temporal outcomes publish atomically, including
/// repeats") is registered with hgraph as an atomic, under `hgl.` and its
/// HGL type's name, the first time hgraph asks for its schema: hgraph holds
/// it whole and compares it with its own equality, which compares the tag,
/// then the payload. An `error` is hgraph's `CanonicalError`, which hgraph
/// registers itself.
template <class V, class E>
struct hgraph::scalar_descriptor<std::expected<V, E>> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return hglrt::detail::named_scalar_meta<std::expected<V, E>>();
    }
};

// A temporal error boundary, `capture(callable, args...)` (the language's
// ERR-7 and ERR-8), and the temporal values of what HGL's errors are: an
// `error` and a `result<T, error>` (ERR-2, ERR-4), with `result` registered
// with hgraph as an atomic (`value_form`, failure.h), by which a trace of
// either is compared and written, and a replay of one is configuration
// hgraph can intern.
//
// ERR-7: "In composition, `capture(callable, args...)` creates a temporal
// error boundary ... read through two connections: `.value` retains the
// normal output type; outputless calls expose only `.error`, a connection
// of `error`". The compiler writes the call a capture covers as a graph of
// its own, `G`, whose `compose` takes the call's connections as ports and
// its other arguments as scalars, and calls the callable with them. hgraph's
// `try_except_` wires that graph as the child of one node, with canonical
// errors: the child's output is forwarded to the field `value` of the
// node's output, and a failure of the child's evaluation is published, as
// hgraph's `CanonicalError`, to the field `error`, or to the whole output
// of a capture of a call with no result. What hgraph does is what ERR-7 and
// ERR-8 ask:
//
//   - "Each evaluation failure ticks its canonical error; before failure
//     the stream is invalid, and later success leaves its retained error
//     valid but unmodified": the error is published in the cycle of the
//     failure, and only then.
//   - "Capture ends the failed pass without rollback or immediate retry.
//     The child remains live for future ordinary work ... Earlier writes
//     remain visible": the child's evaluation stops where it failed, and
//     what its nodes changed stays changed.
//   - "Start/stop failures escape": a failure of a child's `start` or
//     `stop` is not caught, and fails the run.
//   - ERR-4: "On first graph failure, attach original node identity,
//     phase, and evaluation time; propagation/capture preserve them": the
//     error keeps the context it has, and is given the failing node's
//     where it has none.
//
// The boundary is hgraph's `compiled::try_except_`, of the front end for
// generated code (`generated.h`), as the branches of `if` and `switch` are
// its `compiled::switch_`: the child is compiled with hgraph's
// `compile_subgraph`, given the call's other arguments, and the boundary is
// given the call's connections. Each capture is a node of its own, which
// hgraph interns with no other: two given configurations that are `==`, as
// `0.0` and `-0.0` are, stay two.
#pragma once

#include <hglrt/failure.h>
#include <hglrt/key_sets.h>
#include <hglrt/value_text.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <cstddef>
#include <expected>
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
/// Whether an argument of a capture is a connection, an `hgraph::Port`.
template <class A>
inline constexpr bool is_port = false;
template <class S>
inline constexpr bool is_port<hgraph::Port<S>> = true;

/// The argument `argument` of a capture where it is no connection, as a
/// tuple of it, and the empty tuple where it is one: concatenated, the
/// values `compile_subgraph` gives the child's `hgraph::Scalar`s.
template <class A>
auto scalar_part(const A& argument) {
    if constexpr (is_port<A>) {
        return std::tuple<>{};
    } else {
        return std::tuple<const A&>{argument};
    }
}

/// The graph `G` with its output owned by a node of the child: a key set
/// of a dictionary (SET-1) the child gives as its output is published by
/// a node of its own, as hgraph binds `try_except_`'s output to a node's.
/// The primary template is declared only; the partial specialisation
/// below takes `G::compose`'s parameters from its function pointer type.
template <class G, class Compose = decltype(&G::compose)>
struct owned_output;

template <class G, class R, class... P>
struct owned_output<G, R (*)(hgraph::Wiring&, P...)> {
    static constexpr auto name = G::name;

    static R compose(hgraph::Wiring& wiring, P... args) {
        if constexpr (std::is_void_v<R>) {
            G::compose(wiring, args...);
        } else {
            return R{wiring, key_sets_detail::owned_key_set(wiring, G::compose(wiring, args...).erased())};
        }
    }
};
} // namespace detail

/// `capture(callable, args...)` (ERR-7) of the graph `G` the compiler
/// writes for the call: `args` are what `G::compose` takes, the call's
/// connections as ports and its other arguments as values, in the order
/// written. It gives a port of `captured<S>` where `G` gives a port of `S`,
/// and a port of `error` where `G` gives nothing: "outputless calls expose
/// only `.error`".
template <class G, class... Args>
auto capture(hgraph::Wiring& wiring, const Args&... args) {
    using output = typename hgraph::StaticGraphSignature<G>::output_type;
    // The child, compiled with the values of its `hgraph::Scalar`s, and
    // the boundary given its connections, each in the order written.
    hgraph::CompiledSubGraph child = std::apply(
        [&wiring](const auto&... scalars) { return hgraph::compile_subgraph<detail::owned_output<G>>(wiring, scalars...); },
        std::tuple_cat(detail::scalar_part(args)...));
    std::vector<hgraph::WiringPortRef> ports;
    (
        [&] {
            if constexpr (detail::is_port<Args>) {
                ports.push_back(args.erased());
            }
        }(),
        ...);
    const hgraph::Port<void> boundary{
        wiring, hgraph::compiled::try_except_(wiring, ports, std::move(child), capture_options)};
    if constexpr (std::is_void_v<output>) {
        return boundary.template as<hgraph::TS<error>>();
    } else {
        return boundary.template as<captured<typename output::schema>>();
    }
}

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

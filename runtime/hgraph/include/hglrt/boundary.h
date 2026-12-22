// The boundary of a child graph that is given a connection assembled from
// others (EXPR-2, EXPR-9, EXPR-15): `[bid, ask]`, or a struct with a field
// rebound, is a structural port, with a source of its own for each position,
// and no output that holds the whole. A child compiled from its parameters'
// types alone (hgraph's `compile_subgraph`) expects one output for each and
// finds none, so the input it is given never has a value. Here the child is
// compiled with the shape of each connection it is given: the same
// structure, each leaf an input of its own at its position.
#pragma once

#include <hgraph/types/generated.h>

#include <cstddef>
#include <optional>
#include <span>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

namespace detail {
/// Whether `A` is a connection, an `hgraph::Port`.
template <class A>
inline constexpr bool is_port = false;
template <class S>
inline constexpr bool is_port<hgraph::Port<S>> = true;

/// What a child's parameter for its input `input` stands for where it is
/// given `source`: the structure `source` has, a boundary at the path of
/// each leaf. A position with no source keeps none, and is never bound.
inline hgraph::WiringPortRef boundary_shape(const hgraph::WiringPortRef& source, std::size_t input,
                                            const std::vector<std::size_t>& path = {}) {
    if (source.is_null_source()) {
        return source;
    }
    if (!source.is_structural_source()) {
        return hgraph::WiringPortRef::boundary_source(input, path, source.schema);
    }
    std::vector<hgraph::WiringPortRef> children;
    children.reserve(source.structural_children().size());
    for (const auto& child : source.structural_children()) {
        std::vector<std::size_t> position = path;
        position.push_back(children.size());
        children.push_back(boundary_shape(child, input, position));
    }
    return hgraph::WiringPortRef::structural_source(source.schema, std::move(children));
}

/// How many of the parameters `P` before the `I`-th are connections: the
/// input that parameter is, where it is one.
template <std::size_t I, class... P>
constexpr std::size_t inputs_before() {
    constexpr bool ports[] = {is_port<P>..., false};
    std::size_t count = 0;
    for (std::size_t index = 0; index < I; ++index) {
        count += ports[index] ? 1 : 0;
    }
    return count;
}

/// The parameter `P` of a child on `wiring`: its input's shape where it is a
/// connection, and the value `argument` where it is configuration.
template <class P, std::size_t Input, class A>
P child_parameter(hgraph::Wiring& wiring, std::span<const hgraph::WiringPortRef> inputs, const A& argument) {
    if constexpr (is_port<P>) {
        return P{wiring, boundary_shape(inputs[Input], Input)};
    } else {
        return P{typename P::value_type(argument)};
    }
}
} // namespace detail

/// A child graph and the connections it is given, in the order of its inputs.
struct ShapedChild {
    hgraph::CompiledSubGraph graph;
    std::vector<hgraph::WiringPortRef> inputs;
};

/// Compiles the child graph `G` for `args`, what `G::compose` takes: its
/// connections as ports and its other arguments as values, in the order
/// written. Each input keeps the shape of the connection it is given. One a
/// child takes as a `REF` is adapted to a reference on `wiring` first, as
/// hgraph adapts it where the child is wired: that is one output.
template <class G, class... Args>
ShapedChild compile_shaped_child(hgraph::Wiring& wiring, const Args&... args) {
    return [&]<class R, class... P>(R (*)(hgraph::Wiring&, P...)) {
        static_assert(sizeof...(P) == sizeof...(Args),
                      "hglrt::compile_shaped_child: an argument for each parameter of the child");
        std::vector<hgraph::WiringPortRef> inputs;
        std::vector<const hgraph::TSValueTypeMetaData*> schemas;
        (
            [&] {
                if constexpr (detail::is_port<P>) {
                    schemas.push_back(hgraph::schema_descriptor<typename P::schema>::ts_meta());
                    inputs.push_back(
                        hgraph::graph_wiring_detail::adapt_source_for_input(wiring, schemas.back(), args.erased()));
                }
            }(),
            ...);
        hgraph::Wiring child = wiring.child_wiring();
        hgraph::CompiledSubGraph graph = [&]<std::size_t... I>(std::index_sequence<I...>) {
            // The graph's name is on the wiring path while it composes, as
            // hgraph's `compile_subgraph` puts it.
            const hgraph::WiringPathScope path{child, std::string{G::name}};
            const auto compose = [&] {
                return G::compose(
                    child, detail::child_parameter<P, detail::inputs_before<I, P...>()>(child, inputs, args)...);
            };
            if constexpr (std::is_void_v<R>) {
                compose();
                return std::move(child).finish_subgraph(std::nullopt, std::move(schemas));
            } else {
                const auto output = compose();
                return std::move(child).finish_subgraph(output.erased(), std::move(schemas));
            }
        }(std::index_sequence_for<P...>{});
        graph.graph_builder.label(std::string{G::name});
        return ShapedChild{std::move(graph), std::move(inputs)};
    }(&G::compose);
}

} // namespace hglrt

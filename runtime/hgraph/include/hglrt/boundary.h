// The boundary of a child graph that is given a connection assembled from
// others (EXPR-2, EXPR-9, EXPR-15): `[bid, ask]`, or a struct with a field
// rebound, is a structural port, with a source of its own for each position,
// and no output that holds the whole. A child compiled from its parameters'
// types alone (hgraph's `compile_subgraph`) expects one output for each and
// finds none, so the input it is given never has a value. Here the child is
// compiled with the shape of each connection it is given: the same
// structure, each leaf an input of its own at its position. hgraph compiles
// it, as it compiles the child of its own `nested_`.
#pragma once

#include <hglrt/calls.h>

#include <hglrt/control.h>
#include <hglrt/references.h>

#include <hgraph/types/generated.h>

#include <cstddef>
#include <tuple>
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

/// The argument `argument` of a child where it is no connection, as a tuple
/// of it, and the empty tuple where it is one: concatenated, the values of
/// the child's `hgraph::Scalar`s.
template <class A>
auto scalar_part(const A& argument) {
    if constexpr (is_port<A>) {
        return std::tuple<>{};
    } else {
        return std::tuple<const A&>{argument};
    }
}

/// The name of the child graph `G`, where it has one: hgraph takes a graph's
/// name as optional. A reference, as a name need not be a constant expression.
template <class G>
struct named {};
template <class G>
    requires requires { G::name; }
struct named<G> {
    static constexpr auto& name = G::name;
};

/// The child graph `G`, whose result always has a source. A position of an
/// input with no source has none in the child either, and hgraph has nothing
/// to bind where the child returns it: the result is then a connection that
/// never ticks, as the position is. It calls `G` and does not inherit from
/// it, as `G` may be `final`.
template <class G, class Compose = decltype(&G::compose)>
struct sourced {
    using type = G;
};
template <class G, class S, class... P>
struct sourced<G, hgraph::Port<S> (*)(hgraph::Wiring&, P...)> {
    struct type : named<G> {
        static hgraph::Port<S> compose(hgraph::Wiring& wiring, P... parameters) {
            hgraph::Port<S> result = G::compose(wiring, std::forward<P>(parameters)...);
            return result.erased().is_null_source() ? never<S>(wiring) : result;
        }
    };
};
} // namespace detail

namespace detail {
/// Publishes in a child graph the designation a map gives it.
template <class S>
struct WholeInput {
    static constexpr auto name = "hgl.whole_input";

    static const Endpoint& structural_origin(const Endpoint& input) { return input; }

    static void eval(hgraph::In<"whole", hgraph::REF<S>, hgraph::InputValidity::Unchecked> whole,
                     hgraph::Out<hgraph::REF<S>> out) {
        follow_designation(whole, out);
    }
};
} // namespace detail

/// MAP-2, FN-14, EXPR-7: an input a map gives whole to its child, as the
/// child reads it. hgraph gives one made of `separate` connections as one
/// reference, `REF<S>`, and binds no part of a child's input through it. The
/// child then reads the parts from a node of its own. One with a single output
/// is the child's input as it is.
template <class S>
hgraph::Port<S> whole_input(hgraph::Wiring& wiring, const hgraph::Port<S>& input, bool separate) {
    if (!separate) {
        return input;
    }
    return ::hglrt::shared_node<detail::WholeInput<S>>(wiring, input).template as<S>();
}

namespace detail {
/// TIME-10: the source of a child's input of the schema `Input` given `port`,
/// which a child that takes a `REF` is given as `designated` has it.
template <class Input, class S>
hgraph::WiringPortRef child_source(hgraph::Wiring& wiring, const hgraph::Port<S>& port) {
    if constexpr (referenced<Input>::value) {
        return designated(wiring, port).erased();
    } else {
        return port.erased();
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
    using parameters = typename hgraph::StaticGraphSignature<G>::param_types;
    static_assert(std::tuple_size_v<parameters> == sizeof...(Args),
                  "hglrt::compile_shaped_child: an argument for each parameter of the child");
    std::vector<hgraph::WiringPortRef> inputs;
    std::vector<hgraph::WiringPortRef> shapes;
    [&]<std::size_t... I>(std::index_sequence<I...>) {
        (
            [&] {
                using P = std::remove_cvref_t<std::tuple_element_t<I, parameters>>;
                static_assert(detail::is_port<P> == detail::is_port<Args>,
                              "hglrt::compile_shaped_child: a port for each connection, a value for each scalar");
                if constexpr (detail::is_port<P>) {
                    inputs.push_back(hgraph::graph_wiring_detail::adapt_source_for_input(
                        wiring, hgraph::schema_descriptor<typename P::schema>::ts_meta(),
                        detail::child_source<typename P::schema>(wiring, args)));
                    shapes.push_back(
                        hgraph::subgraph_wiring_detail::boundary_shape(inputs.back(), shapes.size(), {}));
                }
            }(),
            ...);
    }(std::index_sequence_for<Args...>{});
    Calls scope(Calls::inputs(inputs));
    hgraph::CompiledSubGraph graph =
        hgraph::subgraph_wiring_detail::compile_subgraph_impl<typename detail::sourced<G>::type>(
            &wiring, shapes, std::tuple_cat(detail::scalar_part(args)...));
    return ShapedChild{std::move(graph), std::move(inputs)};
}

} // namespace hglrt

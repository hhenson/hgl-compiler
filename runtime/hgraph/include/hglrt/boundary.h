// The boundary of a child graph that is given a connection assembled from
// others (EXPR-2, EXPR-9, EXPR-15): `[bid, ask]`, or a struct with a field
// rebound, is a structural port, with a source of its own for each position,
// and no output that holds the whole. A child compiled from its parameters'
// types alone (hgraph's `compile_subgraph`) expects one output for each and
// finds none, so the input it is given never has a value. Here the child is
// compiled with the shape of each connection it is given: the same
// structure, each leaf an input of its own at its position. hgraph compiles
// it, as it compiles the child of its own `nested_`. A captured call
// (capture.h) and each branch of an `if` or a `switch` over a connection
// (CTRL-2) are such children.
#pragma once

#include <hglrt/calls.h>

#include <hglrt/control.h>
#include <hglrt/references.h>

#include <hgraph/types/generated.h>

#include <algorithm>
#include <cstddef>
#include <exception>
#include <optional>
#include <span>
#include <string>
#include <string_view>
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

// ---- The branches of a selection (CTRL-2, EXPR-9, EXPR-15) ----------------

namespace detail {
/// Whether `source`, of the schema `schema`, is made of separate connections.
/// A list of no elements has none, and hgraph binds it as a single output.
inline bool is_split(const hgraph::WiringPortRef& source, const hgraph::TSValueTypeMetaData* schema) {
    return source.is_structural_source() && !source.structural_children().empty() &&
           (schema->kind == hgraph::TSTypeKind::TSB || schema->kind == hgraph::TSTypeKind::TSL);
}

/// The input `ordinal` of a branch at `path`, given `source`, of the schema
/// `schema`: the same structure where it is split, with an input of the
/// branch at each leaf. A position with no source has none there.
inline hgraph::WiringPortRef branch_shape(const hgraph::WiringPortRef& source,
                                          const hgraph::TSValueTypeMetaData* schema, std::size_t ordinal,
                                          std::vector<std::size_t> path) {
    if (!is_split(source, schema)) {
        return !path.empty() && source.is_null_source()
                   ? hgraph::WiringPortRef::null_source(schema)
                   : hgraph::WiringPortRef::boundary_source(ordinal, std::move(path), schema);
    }
    const auto& given = source.structural_children();
    std::vector<hgraph::WiringPortRef> children;
    children.reserve(given.size());
    for (std::size_t index = 0; index < given.size(); ++index) {
        const auto* part =
            schema->kind == hgraph::TSTypeKind::TSB ? schema->fields()[index].type : schema->element_ts();
        auto inner = path;
        inner.push_back(index);
        children.push_back(branch_shape(given[index], part, ordinal, std::move(inner)));
    }
    return hgraph::WiringPortRef::structural_source(schema, std::move(children));
}

/// How many of the first `I` of a child's parameters `P` are connections.
template <class P, std::size_t I>
consteval std::size_t ports_before() {
    return []<std::size_t... K>(std::index_sequence<K...>) {
        return (std::size_t{0} + ... +
                std::size_t{is_port<std::remove_cvref_t<std::tuple_element_t<K, P>>> ? 1U : 0U});
    }(std::make_index_sequence<I>{});
}

/// Compiles the branch `G`, whose inputs have `shapes`, as hgraph's
/// `compile_subgraph` compiles one with an input for each connection. A
/// position with no source has nothing to bind where the branch returns it:
/// the result is then a connection that never ticks, as the position is.
template <class G, class... Scalars>
hgraph::CompiledSubGraph compile_split_branch(hgraph::Wiring& wiring,
                                              std::span<const hgraph::WiringPortRef> shapes,
                                              const Scalars&... scalars) {
    using signature = hgraph::StaticGraphSignature<G>;
    using parameters = typename signature::param_types;
    [[maybe_unused]] const auto values = std::tie(scalars...);
    hgraph::Wiring child = wiring.child_wiring();
    std::vector<const hgraph::TSValueTypeMetaData*> schemas;
    const auto parameter = [&]<std::size_t I>() {
        using P = std::remove_cvref_t<std::tuple_element_t<I, parameters>>;
        constexpr std::size_t ports = ports_before<parameters, I>();
        if constexpr (is_port<P>) {
            return P{child, shapes[ports]};
        } else {
            return P{static_cast<typename P::value_type>(std::get<I - ports>(values))};
        }
    };
    std::string label = "branch";
    if constexpr (requires { G::name; }) {
        label = G::name;
    }
    auto compiled = [&]<std::size_t... I>(std::index_sequence<I...>) {
        (
            [&] {
                using P = std::remove_cvref_t<std::tuple_element_t<I, parameters>>;
                if constexpr (is_port<P>) {
                    schemas.push_back(hgraph::schema_descriptor<typename P::schema>::ts_meta());
                }
            }(),
            ...);
        // WIR-4: a failure while the child is composed names it.
        const hgraph::WiringPathScope within{child, label};
        std::optional<hgraph::WiringPortRef> result;
        if constexpr (std::is_void_v<typename signature::output_type>) {
            G::compose(child, parameter.template operator()<I>()...);
        } else {
            const auto given = G::compose(child, parameter.template operator()<I>()...);
            using S = typename std::remove_cvref_t<decltype(given)>::schema;
            result = given.erased().is_null_source() ? never<S>(child).erased() : given.erased();
        }
        return std::move(child).finish_subgraph(std::move(result), std::move(schemas));
    }(std::make_index_sequence<std::tuple_size_v<parameters>>{});
    compiled.graph_builder.label(std::move(label));
    return compiled;
}
} // namespace detail

/// The connections given to a selection, and the shape each has in a branch.
struct BranchInputs {
    /// What `switch_` is given.
    std::vector<hgraph::WiringPortRef> sources;
    /// The boundary input of a branch for each of `sources`, which names no
    /// node: a branch composed as it is selected keeps a copy (FN-9). Empty
    /// where each source is a single output, as hgraph takes a branch's
    /// inputs to be.
    std::vector<hgraph::WiringPortRef> shapes;
};

/// CTRL-2, CTRL-7: the connections `given` to each branch of a selection, in
/// the order of the branches' inputs. Where one is made of separate
/// connections, each branch has the same structure, with an input at each
/// leaf's path, and a position with no source has none there either.
///
/// TYPE-12: a connection given to a `signal` has the schema `SIGNAL`, which has
/// no positions. Beside a split connection each is given to the `switch_`
/// under its producer's schema. The branch's own port is still a `SIGNAL`.
inline BranchInputs branch_inputs(std::span<const hgraph::WiringPortRef> given) {
    BranchInputs inputs;
    inputs.sources.assign(given.begin(), given.end());
    if (std::ranges::none_of(inputs.sources, [](const auto& source) {
            return detail::is_split(source, source.declared_source_view());
        })) {
        return inputs;
    }
    inputs.shapes.reserve(inputs.sources.size());
    for (auto& source : inputs.sources) {
        if (source.schema->kind == hgraph::TSTypeKind::SIGNAL) {
            source.schema = hgraph::TypeRegistry::instance().dereference(source.declared_source_view());
            source.observation_schema = nullptr;
        }
        inputs.shapes.push_back(detail::branch_shape(source, source.schema, inputs.shapes.size(), {}));
    }
    return inputs;
}

/// Compiles the branch `G` of a selection whose inputs have `shapes`
/// ([`BranchInputs`]), given `scalars`, the values it is configured with.
template <class G, class... Scalars>
[[nodiscard]] hgraph::CompiledSubGraph compile_branch(hgraph::Wiring& wiring,
                                                      std::span<const hgraph::WiringPortRef> shapes,
                                                      const Scalars&... scalars) {
    if (shapes.empty()) {
        return hgraph::compile_subgraph<G>(wiring, scalars...);
    }
    return detail::compile_split_branch<G>(wiring, shapes, scalars...);
}

/// FN-3, CTRL-7: resolve the parent's sources before entering the child.
/// Each leaf in the boundary shape uses its source's ordinal and path.
template <class G, class... Scalars>
[[nodiscard]] hgraph::CompiledSubGraph compile_branch(hgraph::Wiring& wiring, const BranchInputs& inputs,
                                                      const Scalars&... scalars) {
    Calls scope(Calls::inputs(inputs.sources));
    return compile_branch<G>(wiring, inputs.shapes, scalars...);
}

/// [`compile_branch`] of a branch identified by `graph` that is composed as it
/// is selected, on the live `wiring`, with the failure context of
/// [`compile_deferred_subgraph`] (FN-9, RUN-4, CRUN-6).
template <class G, class... Scalars>
[[nodiscard]] hgraph::CompiledSubGraph compile_deferred_branch(std::string_view graph, hgraph::Wiring& wiring,
                                                               std::span<const hgraph::WiringPortRef> shapes,
                                                               const Scalars&... scalars) {
    try {
        return compile_branch<G>(wiring, shapes, scalars...);
    } catch (...) {
        detail::rethrow_construction_failure(std::current_exception(), graph);
    }
}

/// `boundary`, what a branch composed as it is selected declares before that,
/// for `inputs`: hgraph looks for each leaf's path in the declared schema, and
/// a `SIGNAL` has none (TYPE-12).
[[nodiscard]] inline hgraph::SubGraphBoundary branch_boundary(hgraph::SubGraphBoundary boundary,
                                                              const BranchInputs& inputs) {
    for (std::size_t index = 0; index < inputs.shapes.size(); ++index) {
        auto& declared = boundary.input_schemas.at(index);
        if (declared->kind == hgraph::TSTypeKind::SIGNAL) {
            declared = inputs.sources[index].schema;
        }
    }
    return boundary;
}

} // namespace hglrt

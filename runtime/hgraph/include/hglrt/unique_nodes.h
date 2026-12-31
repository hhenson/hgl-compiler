// Nodes that hgraph interns with no other: the client of a service, two of
// which are two however equal (CSVC-14), and a node whose configuration has an
// `==` that leaves out what it publishes, a key with parts among them (TYPE-25).
#pragma once

#include <hgraph/runtime/node.h>
#include <hgraph/types/generated.h>

#include <array>
#include <cstddef>
#include <span>
#include <tuple>
#include <type_traits>
#include <typeindex>
#include <utility>

namespace hglrt::detail {

/// Adds `builder` with its input endpoint built from `inputs`, without
/// interning it against another node (CSVC-14, SVC-51, EXPR-9). Defined in
/// `unique_nodes.cpp` so this header does not bring in hgraph's full wiring front
/// end (`graph_wiring.h`).
hgraph::WiringPortRef add_unique(hgraph::Wiring& wiring, std::type_index type, hgraph::NodeBuilder builder,
                                 std::span<const hgraph::WiringPortRef> inputs, hgraph::Value scalars);

/// Adds the node `N`, one that hgraph interns with no other. `arguments` are its
/// hook's, in order: a port for each input, and the value of each scalar.
template <class N, class... Arguments>
hgraph::WiringPortRef unique_node(hgraph::Wiring& wiring, const Arguments&... arguments) {
    using signature = hgraph::StaticNodeSignature<N>;
    using parameters = typename signature::wire_param_types;
    std::array<hgraph::WiringPortRef, signature::input_count()> inputs;
    // A node with no scalar has no schema of them.
    const auto* schema = signature::scalar_schema();
    hgraph::Value scalars =
        schema == nullptr ? hgraph::Value{} : hgraph::graph_wiring_detail::make_concrete_scalars(wiring, schema);
    [[maybe_unused]] std::size_t next = 0;
    const auto assign = [&]<class Parameter>(const auto& argument) {
        if constexpr (hgraph::static_node_detail::is_input_selector<Parameter>::value) {
            inputs[next++] = hgraph::graph_wiring_detail::adapt_source_for_input(
                wiring, hgraph::static_node_detail::input_selector_traits<Parameter>::ts_meta(),
                argument.erased());
        } else {
            scalars.as_bundle().begin_mutation()[Parameter::field_name.sv()].set(argument);
        }
    };
    [&]<std::size_t... I>(std::index_sequence<I...>) {
        (assign.template operator()<std::tuple_element_t<I, parameters>>(arguments), ...);
    }(std::index_sequence_for<Arguments...>{});
    return add_unique(wiring, typeid(N), hgraph::graph_wiring_detail::build_node_builder<N>(),
                      std::span<const hgraph::WiringPortRef>{inputs}, std::move(scalars));
}

} // namespace hglrt::detail
